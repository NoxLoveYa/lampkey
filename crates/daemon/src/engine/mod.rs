//! The engine thread: owns every provider, the device table and the lighting state.
//!
//! Vendor SDKs are global and not thread-safe, so all provider calls run here. The thread blocks on its command
//! channel and wakes only for a GUI request, a USB event or the end of the daemon. The one timer is a short, bounded
//! retry after a USB event, for a board the SDK does not list yet.

mod calibration;
mod devices;
mod fn_queries;
mod host;
mod layout_check;
mod legends;
mod profile_store;
mod profiles;
mod providers;
mod render;
mod requests;
mod scene;
mod signs;
mod sleep;
mod store;

#[cfg(test)]
pub(crate) mod fake;
#[cfg(test)]
mod test_renderer;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io, mem,
    path::PathBuf,
    sync::{
        Arc, Mutex, Weak,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use led_core::{
    BoardEvent, Brand, DeviceId, HidBus, KeyId, KeyPress, KeyState, Layer, Provider, ProviderError,
    device::{DeviceStatus, Event, SdkOffer},
    ipc::{Request, Response},
    profile::ActiveProfile,
    provider::{ProviderFactory, RefusedBoard},
    settings::OnExit,
};
use platform::{
    raw_input::KeyNeeds,
    system_events::{PowerEvent, UsbEvent, UsbId},
    tray::TrayModel,
};

use crate::client::Client;
pub use calibration::IDLE as CALIBRATION_IDLE;
/// How often the keys down are asked about: a release lost to an elevated window ends their light within this.
pub const HELD_CHECK: Duration = Duration::from_secs(1);
use devices::Device;
use fn_queries::FnQueries;
pub use host::Host;
use legends::Legends;
use profile_store::ProfileStore;
use profiles::Draft;
pub use scene::compositor;
use scene::{RendererFactory, Scene};
use signs::Signs;
use sleep::Sleep;
pub use sleep::UNIT as SLEEP_UNIT;
use store::DevicesStore;

/// After a USB event the SDK may not list the board yet (or still lists an unplugged one). The engine asks again
/// `max` times, `delay` apart, and then stops.
#[derive(Debug, Clone, Copy)]
pub struct Retry {
    pub delay: Duration,
    pub max: u32,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            delay: Duration::from_millis(300),
            max: 6,
        }
    }
}

pub struct EngineConfig {
    pub brands: &'static [Brand],
    /// The keyboards of the brands without a vendor library: `platform::hid::bus()`.
    pub hid: &'static dyn HidBus,
    /// `None`: layout choices are not remembered.
    pub devices_file: Option<PathBuf>,
    /// `None` for these two: nothing is read or written and the profile lives in memory.
    pub profiles_dir: Option<PathBuf>,
    pub settings_file: Option<PathBuf>,
    /// Where `installed.json` and the vendor libraries live (`Paths::providers_dir`). `None`: only a factory's own
    /// `library_override` can load.
    pub providers_dir: Option<PathBuf>,
    /// What the vendor SDKs of boards without one are offered from: `catalog::load` of the cache dir, else the
    /// embedded catalog.
    pub catalog: catalog::Catalog,
    pub retry: Retry,
    /// How long a calibration may go without a request: `calibration::IDLE` outside tests.
    pub calibration_idle: Duration,
    /// How often the keys down are asked about ([`Host::check_held_keys`]): [`HELD_CHECK`] outside tests.
    pub held_check: Duration,
    /// What the idle times of the settings count in: a minute ([`SLEEP_UNIT`]) outside tests.
    pub sleep_unit: Duration,
    /// Builds the renderer of a profile's layers: `scene::compositor` outside tests.
    pub renderer: RendererFactory,
    pub host: Arc<dyn Host>,
}

enum Command {
    Request {
        client: Client,
        request: Request,
        reply: Sender<Response>,
    },
    ClientGone(u64),
    /// A key went down or up (key repeat is already dropped).
    Key(KeyPress, KeyState),
    /// Something is told of a keyboard itself.
    Board(BoardEvent),
    /// A board that was asked has answered, or will not.
    Answered,
    /// The input window gives up a key it had named as down.
    LetGo(KeyPress),
    /// Some key went down: all that is told of a key that nothing needs to know.
    Press,
    /// Windows says that a key is down.
    StillHeld,
    /// No key is down any more.
    AllUp,
    Power(PowerEvent),
    /// The tray's install item: tells the open GUIs to show provider's consent dialog. `reply`: someone was told.
    OpenInstall {
        provider: String,
        reply: Sender<bool>,
    },
    /// Asks whether a timer is armed: lets a test see that a static profile has none.
    #[cfg(test)]
    Armed(Sender<bool>),
    /// Moves the sleep mode's time on and does what is due then. Answers whether it still has a timer.
    #[cfg(test)]
    Pass(Duration, Sender<bool>),
    /// Every USB device present right now; replaces what the engine knew.
    UsbSnapshot(Vec<UsbId>),
    /// A USB device came or went. `present` is the list read right after, `None` when it could not be read.
    Usb {
        event: UsbEvent,
        present: Option<Vec<UsbId>>,
    },
    /// Release the providers and stop. `done` gets a message when the boards are back to their own lighting.
    Shutdown {
        done: Sender<()>,
    },
}

/// The other threads' way to the engine. Clones share one engine.
#[derive(Clone)]
pub struct EngineHandle {
    /// Shared so that the engine can reach itself without keeping its own channel open.
    tx: Arc<Sender<Command>>,
    join: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl EngineHandle {
    pub fn spawn(config: EngineConfig) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let tx = Arc::new(tx);
        let engine = Engine::new(config, Arc::downgrade(&tx));
        let join = thread::Builder::new()
            .name("lampkey-engine".into())
            .spawn(move || engine.run(rx))?;
        Ok(Self {
            tx,
            join: Arc::new(Mutex::new(Some(join))),
        })
    }

    /// Runs `request` on the engine and waits for its reply.
    pub fn request(&self, client: &Client, request: Request) -> Response {
        let (reply, wait) = mpsc::channel();
        let command = Command::Request {
            client: client.clone(),
            request,
            reply,
        };
        match self.tx.send(command) {
            Ok(()) => wait.recv().unwrap_or_else(|_| stopped()),
            Err(_) => stopped(),
        }
    }

    pub fn client_gone(&self, id: u64) {
        let _ = self.tx.send(Command::ClientGone(id));
    }

    pub fn key(&self, press: impl Into<KeyPress>, state: KeyState) {
        let _ = self.tx.send(Command::Key(press.into(), state));
    }

    /// Something is told of a keyboard itself.
    pub fn board_event(&self, event: BoardEvent) {
        let _ = self.tx.send(Command::Board(event));
    }

    pub fn pressed(&self) {
        let _ = self.tx.send(Command::Press);
    }

    pub fn let_go(&self, press: impl Into<KeyPress>) {
        let _ = self.tx.send(Command::LetGo(press.into()));
    }

    pub fn still_held(&self) {
        let _ = self.tx.send(Command::StillHeld);
    }

    pub fn all_up(&self) {
        let _ = self.tx.send(Command::AllUp);
    }

    pub fn power(&self, event: PowerEvent) {
        let _ = self.tx.send(Command::Power(event));
    }

    /// Sends `Event::OpenInstall` to the GUIs that listen for devices. `false`: none does, so the caller starts one.
    pub fn open_install(&self, provider: &str) -> bool {
        let (reply, wait) = mpsc::channel();
        let command = Command::OpenInstall {
            provider: provider.to_owned(),
            reply,
        };
        self.tx.send(command).is_ok() && wait.recv().unwrap_or(false)
    }

    /// True while the engine has a timer: an animated scene, a USB retry or a check of Caps Lock. Answered after
    /// every command sent before.
    #[cfg(test)]
    pub fn armed(&self) -> bool {
        let (reply, wait) = mpsc::channel();
        self.tx
            .send(Command::Armed(reply))
            .expect("the engine runs");
        wait.recv().expect("the engine answers")
    }

    #[cfg(test)]
    pub fn pass(&self, by: Duration) -> bool {
        let (reply, wait) = mpsc::channel();
        self.tx
            .send(Command::Pass(by, reply))
            .expect("the engine runs");
        wait.recv().expect("the engine answers")
    }

    pub fn usb_snapshot(&self, present: Vec<UsbId>) {
        let _ = self.tx.send(Command::UsbSnapshot(present));
    }

    /// `present` is every USB device plugged in after `event`, read anew each time: the engine never tracks arrivals
    /// and removals itself, so a missed or doubled event cannot leave it with a wrong count.
    pub fn usb(&self, event: UsbEvent, present: Option<Vec<UsbId>>) {
        let _ = self.tx.send(Command::Usb { event, present });
    }

    /// Returns every provider to the vendor's lighting and stops the engine. Safe to call again.
    pub fn shutdown(&self) {
        let (done, wait) = mpsc::channel();
        if self.tx.send(Command::Shutdown { done }).is_ok() {
            let _ = wait.recv(); // an error means the engine ended first
        }
        let join = self.join.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(join) = join {
            let _ = join.join();
        }
    }
}

/// The time to wait for `due`, rounded up to a whole millisecond. The wait is in ms: rounded down, the thread wakes
/// a fraction early, finds nothing due, and waits (and is scheduled) a second time for every frame.
fn wait_until(due: Instant) -> Duration {
    let left = due.saturating_duration_since(Instant::now());
    Duration::from_millis(left.as_nanos().div_ceil(1_000_000) as u64)
}

fn stopped() -> Response {
    Response::Error("Lampkey is shutting down".into())
}

enum SlotState {
    Unloaded,
    Loaded(Box<dyn Provider>),
    /// The SDK is missing or failed to load; the status says which.
    Unavailable(DeviceStatus),
}

struct Slot {
    brand: &'static Brand,
    state: SlotState,
    /// The connection that unloaded this provider and has not loaded it again: its library is being replaced, so
    /// nothing loads it meanwhile. Ends with `ReloadProvider` or when that connection closes.
    held: Option<u64>,
}

impl Slot {
    fn provider(&mut self) -> Option<&mut dyn Provider> {
        match &mut self.state {
            SlotState::Loaded(p) => Some(p.as_mut()),
            _ => None,
        }
    }
}

/// Clients that asked for device events.
#[derive(Default)]
struct Bus {
    clients: Vec<Client>,
}

impl Bus {
    fn subscribe(&mut self, client: Client) {
        if !self.clients.iter().any(|c| c.id == client.id) {
            self.clients.push(client);
        }
    }

    fn unsubscribe(&mut self, id: u64) {
        self.clients.retain(|c| c.id != id);
    }

    fn has(&self, id: u64) -> bool {
        self.clients.iter().any(|c| c.id == id)
    }

    fn push(&mut self, event: Event) {
        self.deliver(event);
    }

    /// Queues `event` for every open client; returns how many there were.
    fn deliver(&mut self, event: Event) -> usize {
        self.clients.retain(|c| !c.outbox.is_closed());
        for client in &self.clients {
            client.outbox.push_event(event.clone());
        }
        self.clients.len()
    }

    /// Whether anyone still listens (a client whose connection closed does not count).
    fn has_clients(&mut self) -> bool {
        self.clients.retain(|c| !c.outbox.is_closed());
        !self.clients.is_empty()
    }
}

/// Raw Input as the engine last asked for it.
#[derive(Default)]
struct InputState {
    needs: KeyNeeds,
    /// Keys physically down, from the events since the registration.
    down: BTreeMap<KeyPress, Struck>,
    /// Some key was pressed that is not named, and nothing has said yet that all are up (the sleep mode). The input
    /// window asks about these, not the engine.
    unnamed: bool,
    /// When a key was last pressed or released, or Windows last said that one is held.
    vouched: Option<Instant>,
    /// When the keys down by name are asked about next; stale while none is.
    check_at: Option<Instant>,
}

/// A press as the effects get it, settled when the key goes down.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Struck {
    /// The key it types.
    typed: KeyId,
    /// The keyboard it was pressed on and the key that lies where it was made, when the board told.
    lies: Option<(DeviceId, KeyId)>,
}

impl Struck {
    /// The key it is on the board `id`: where it lies on the one it was pressed on, what it types on every other.
    fn on(&self, id: &DeviceId) -> KeyId {
        match &self.lies {
            Some((board, key)) if board == id => *key,
            _ => self.typed,
        }
    }
}

impl From<KeyId> for Struck {
    fn from(typed: KeyId) -> Self {
        Self { typed, lies: None }
    }
}

/// Why animation may be paused.
#[derive(Default)]
struct PauseState {
    locked: bool,
    display_off: bool,
}

/// What subscribers and the tray were last told.
#[derive(Default)]
struct Published {
    active: Option<ActiveProfile>,
    tray: Option<TrayModel>,
}

struct Pending {
    slot: usize,
    due: Instant,
    /// Retries done so far.
    attempt: u32,
}

struct Engine {
    slots: Vec<Slot>,
    hid: &'static dyn HidBus,
    devices: Vec<Device>,
    /// USB devices present, from the snapshot and the events since.
    usb: Vec<UsbId>,
    store: DevicesStore,
    /// What the vendor SDKs of boards without one are offered from: the cached catalog, else the embedded one.
    catalog: catalog::Catalog,
    installs: Option<catalog::Installs>,
    /// Boards (by placeholder id) the tray already announced as needing their SDK in this run.
    notified: HashSet<DeviceId>,
    /// `Topic::Devices`.
    bus: Bus,
    retry: Retry,
    pending: Vec<Pending>,
    calibration_idle: Duration,
    held_check: Duration,
    profiles: ProfileStore,
    draft: Option<Draft>,
    /// One per keyboard that has a layout; see `render.rs`.
    scenes: HashMap<DeviceId, Scene>,
    /// The layers the scenes were built from: a different set makes new scenes.
    built: Option<Vec<Layer>>,
    renderer: RendererFactory,
    host: Arc<dyn Host>,
    epoch: Instant,
    /// `Topic::Preview`.
    preview: Bus,
    /// `Topic::Profiles`.
    profile_bus: Bus,
    profiles_dirty: bool,
    published: Published,
    input: InputState,
    signs: Signs,
    fn_queries: FnQueries,
    /// The boards a window shows or the light for profiles follows, and what they told.
    legends: Legends,
    /// The boards that were in a layout check or a calibration at the last look.
    held_back: Vec<DeviceId>,
    sleep: Sleep,
    /// The switch of the tray and the window. Not kept: a daemon always starts with the light on, so a keyboard that
    /// is dark for no reason one can remember is lit after a restart.
    light: bool,
    pause: PauseState,
    was_paused: bool,
    /// The brightness the boards were last sent at.
    factor_sent: f32,
    /// The latest frame write error of the request being handled.
    write_error: Option<String>,
    /// The boards a frame write found gone since the last key: nothing is pushed while all is well.
    lost: Vec<DeviceId>,
    /// The host was told a timer is armed.
    fine_timer: bool,
}

impl Engine {
    fn new(config: EngineConfig, own: Weak<Sender<Command>>) -> Self {
        Self {
            hid: config.hid,
            fn_queries: FnQueries::new(own),
            legends: Legends::default(),
            held_back: Vec::new(),
            sleep: Sleep::new(config.sleep_unit),
            light: true,
            signs: Signs::new(config.settings_file.as_deref()),
            profiles: ProfileStore::load(config.profiles_dir, config.settings_file),
            draft: None,
            scenes: HashMap::new(),
            built: None,
            renderer: config.renderer,
            host: config.host,
            epoch: Instant::now(),
            preview: Bus::default(),
            profile_bus: Bus::default(),
            profiles_dirty: false,
            published: Published::default(),
            input: InputState::default(),
            pause: PauseState::default(),
            was_paused: false,
            factor_sent: f32::NAN,
            write_error: None,
            lost: Vec::new(),
            fine_timer: false,
            slots: config
                .brands
                .iter()
                .map(|brand| Slot {
                    brand,
                    state: SlotState::Unloaded,
                    held: None,
                })
                .collect(),
            devices: Vec::new(),
            usb: Vec::new(),
            store: DevicesStore::load(config.devices_file),
            catalog: config.catalog,
            installs: config.providers_dir.map(catalog::Installs::new),
            notified: HashSet::new(),
            bus: Bus::default(),
            retry: config.retry,
            pending: Vec::new(),
            calibration_idle: config.calibration_idle,
            held_check: config.held_check,
        }
    }

    /// The thread blocks in `recv` until a command arrives, or in `recv_timeout` while something is due: the
    /// earliest animated scene or a USB retry. A static profile arms no timer.
    fn run(mut self, rx: mpsc::Receiver<Command>) {
        self.host.settings(self.profiles.settings());
        self.reconcile();
        self.publish_changes();
        loop {
            let mut wake = self.next_timer();
            // `recv_timeout` hands out a waiting command before it looks at the clock: a steady stream of them
            // (a GUI polling) would starve the frames and the USB retries.
            if wake.is_some_and(|due| due <= Instant::now()) {
                self.run_due();
                wake = self.next_timer();
            }
            // The finer tick is for frames; a calibration's idle deadline is minutes away and needs none.
            self.set_fine_timer(self.next_wake().is_some());
            let command = match wake {
                None => match rx.recv() {
                    Ok(command) => command,
                    Err(_) => break,
                },
                Some(due) => match rx.recv_timeout(wait_until(due)) {
                    Ok(command) => command,
                    Err(RecvTimeoutError::Timeout) => {
                        self.run_due();
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                },
            };
            match command {
                Command::Request {
                    client,
                    request,
                    reply,
                } => {
                    let down = self.disconnected();
                    self.write_error = None;
                    // The GUI offers "Undo" for a switch change and shows the layout, so it must hear that these hold.
                    let holds = matches!(
                        request,
                        Request::SetSwitch { .. }
                            | Request::SetLayoutOverride { .. }
                            | Request::SetLight(_)
                    );
                    // Someone changes the light in the window: they want to see it. Questions are asked by themselves.
                    if !matches!(
                        request,
                        Request::ListDevices
                            | Request::Subscribe(_)
                            | Request::Unsubscribe(_)
                            | Request::ShowLabels { .. }
                            | Request::GetLayout { .. }
                            | Request::GetFrame { .. }
                            | Request::ListProfiles
                            | Request::GetProfile { .. }
                            | Request::GetSettings
                    ) {
                        self.sleep.seen(Instant::now(), None);
                    }
                    let mut response = self.handle(&client, request);
                    self.reconcile();
                    // The change holds and goes out again when the board answers; the caller still hears why not now.
                    if let (Response::Ok, Some(error)) = (&response, self.write_error.take()) {
                        response = if holds {
                            Response::Applied(format!("the keyboard did not get it: {error}"))
                        } else {
                            Response::Error(error)
                        };
                    }
                    self.retry_new_disconnects(&down);
                    self.publish_changes();
                    let _ = reply.send(response);
                    continue;
                }
                Command::ClientGone(id) => self.client_gone(id),
                Command::Key(press, state) => {
                    self.heard(|engine| engine.on_key(press, state));
                    continue;
                }
                Command::LetGo(press) => {
                    self.heard(|engine| engine.on_let_go(press));
                    continue;
                }
                Command::Press => {
                    self.heard(Self::on_press);
                    continue;
                }
                Command::Board(event) => {
                    self.heard(|engine| engine.on_board_event(event));
                    continue;
                }
                Command::Answered => {
                    self.heard(|engine| {
                        engine.take_fn_layers();
                        engine.update_legends();
                    });
                    continue;
                }
                Command::StillHeld => {
                    self.heard(Self::on_still_held);
                    continue;
                }
                Command::AllUp => {
                    self.input.unnamed = false;
                    continue;
                }
                Command::Power(event) => {
                    // A pattern sent again may find its board gone, which no round after this one would retry.
                    let down = self.disconnected();
                    self.on_power(event);
                    self.retry_new_disconnects(&down);
                }
                Command::OpenInstall { provider, reply } => {
                    let heard = self.bus.deliver(Event::OpenInstall { provider });
                    let _ = reply.send(heard > 0);
                    continue;
                }
                #[cfg(test)]
                Command::Armed(reply) => {
                    let armed = self.next_wake().is_some() || self.signs.next_check().is_some();
                    let _ = reply.send(armed);
                    continue;
                }
                #[cfg(test)]
                Command::Pass(by, reply) => {
                    self.sleep.age(by);
                    self.signs.age(by);
                    self.fn_queries.age(by);
                    self.legends.age(by);
                    // A calibration counts on the engine clock: its time runs out sooner instead.
                    self.calibration_idle = self.calibration_idle.saturating_sub(by);
                    self.input.vouched = self.input.vouched.map(|at| at - by);
                    self.run_due();
                    let timed = self.sleep.next(self.profiles.settings()).is_some()
                        || self.next_mouse_ask().is_some();
                    let _ = reply.send(timed);
                    continue;
                }
                Command::UsbSnapshot(present) => {
                    self.usb = present;
                    for slot in 0..self.slots.len() {
                        self.refresh_slot(slot, 0);
                    }
                }
                Command::Usb { event, present } => self.on_usb(event, present),
                Command::Shutdown { done } => {
                    self.finish();
                    let _ = done.send(());
                    return;
                }
            }
            let down = self.disconnected();
            self.reconcile();
            self.retry_new_disconnects(&down);
            self.publish_changes();
        }
        self.finish();
    }

    /// A key is handled without the round that follows a command, which is too much for every press. A write it
    /// made that finds a board gone brings the round on, so that board is retried and told.
    fn heard(&mut self, handle: impl FnOnce(&mut Self)) {
        self.lost.clear();
        handle(self);
        if !self.lost.is_empty() {
            let mut down = self.disconnected();
            down.retain(|id| !self.lost.contains(id));
            self.reconcile();
            self.retry_new_disconnects(&down);
            self.publish_changes();
        }
    }

    /// What a wake-up does: the USB retries and the frames that are due.
    fn run_due(&mut self) {
        let down = self.disconnected();
        self.retry_due();
        self.update_sleep();
        self.reconcile();
        self.render_due();
        self.check_signs();
        self.run_calibrations();
        // A calibration that just ended hands its board back to the effect, which may read keys.
        self.update_input();
        self.compose_returned();
        // Gives up on the questions that are overdue.
        self.take_fn_layers();
        self.check_held_keys();
        self.retry_new_disconnects(&down);
        self.publish_changes();
    }

    /// The next time the engine must wake: [`Self::next_wake`] or the idle deadline of a calibration.
    fn next_timer(&self) -> Option<Instant> {
        [
            self.next_wake(),
            self.next_calibration_deadline(),
            self.next_held_check(),
            self.signs.next_check(),
            self.signs.next_fn_release(),
            self.signs.next_blink().map(|at| self.legends.wake_for(at)),
            self.fn_queries.next_expiry(),
            self.next_legends(),
            self.sleep.next(self.profiles.settings()),
            self.next_mouse_ask(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn set_fine_timer(&mut self, on: bool) {
        if on != self.fine_timer {
            self.fine_timer = on;
            self.host.fine_timer(on);
        }
    }

    /// Ends the engine. `Restore` hands every board back to its own lighting; `Keep` leaves what is shown, which
    /// means dropping the providers without their `release` (the Wooting one resets the SDK when dropped).
    fn finish(&mut self) {
        // Nothing more is asked of a board that is about to be reset.
        self.fn_queries.clear();
        // A test pattern or a lit check key must not outlive the daemon, `Keep` or not.
        for idx in 0..self.devices.len() {
            requests::end_check(&mut self.slots, &mut self.devices, idx);
            calibration::end_calibration(&mut self.slots, &mut self.devices, idx);
        }
        if self.profiles.settings().on_exit != OnExit::Keep {
            self.release_all();
            return;
        }
        self.leave_lit();
        for slot in &mut self.slots {
            if let SlotState::Loaded(provider) = mem::replace(&mut slot.state, SlotState::Unloaded)
            {
                log::info!("{}: left as it is", slot.brand.factory.id());
                mem::forget(provider);
            }
        }
    }

    fn release_all(&mut self) {
        for slot in &mut self.slots {
            if let Some(provider) = slot.provider() {
                provider.release();
                log::info!("{}: released", slot.brand.factory.id());
            }
        }
    }

    fn client_gone(&mut self, id: u64) {
        self.bus.unsubscribe(id);
        self.preview.unsubscribe(id);
        self.legends.unwatch(id);
        self.profile_bus.unsubscribe(id);
        self.release_holds(id);
        if self.draft.as_ref().is_some_and(|d| d.owner == id) {
            self.draft = None;
        }
        // A check or a calibration lights the board; without its GUI nobody can finish it.
        for idx in 0..self.devices.len() {
            let Some(live) = self.devices[idx].live.as_ref() else {
                continue;
            };
            let owns_check = live.check.as_ref().is_some_and(|c| c.client == id);
            let owns_calibration = live.calibration.as_ref().is_some_and(|c| c.client == id);
            if owns_check {
                requests::end_check(&mut self.slots, &mut self.devices, idx);
            }
            if owns_calibration {
                calibration::end_calibration(&mut self.slots, &mut self.devices, idx);
            }
        }
    }

    /// Sends subscribers what changed since they were last told.
    fn publish_changes(&mut self) {
        self.update_legends();
        for dev in &mut self.devices {
            let entry = dev.entry();
            if dev.published.as_ref() != Some(&entry) {
                dev.published = Some(entry.clone());
                self.bus.push(Event::DeviceChanged(entry));
            }
        }
        self.publish_profiles();
        self.announce_missing_sdks();
    }

    fn matching_slots(&self, id: UsbId) -> Vec<usize> {
        (0..self.slots.len())
            .filter(|&s| matches_usb(self.slots[s].brand.factory, id))
            .collect()
    }

    /// Plugged-in boards that `slot`'s factory drives.
    fn present(&self, slot: usize) -> usize {
        let factory = self.slots[slot].brand.factory;
        self.usb
            .iter()
            .filter(|&&u| matches_usb(factory, u))
            .count()
    }

    fn on_usb(&mut self, event: UsbEvent, present: Option<Vec<UsbId>>) {
        let (UsbEvent::Arrived(id) | UsbEvent::Removed(id)) = event;
        match present {
            Some(present) => self.usb = present,
            None => log::warn!("cannot list the USB devices: the board count may be stale"),
        }
        let mut by_board = self.signs.locking() || self.signs.fn_down();
        let slots = self.matching_slots(id);
        if let UsbEvent::Removed(_) = event {
            by_board |= self.forget_fn_layers(id, &slots);
        }
        for &slot in &slots {
            self.refresh_slot(slot, 0);
        }
        if by_board && !slots.is_empty() {
            self.show_signs_anew();
        }
    }

    /// Devices whose last write failed or whose board went away.
    fn disconnected(&self) -> Vec<DeviceId> {
        self.devices
            .iter()
            .filter(|d| d.live.is_some() && d.status == DeviceStatus::Disconnected)
            .map(|d| d.id.clone())
            .collect()
    }

    /// A write that fails while USB still shows the board (a glitch, not an unplug) leaves no event to wait for:
    /// ask the provider again soon, the same way as after a USB event. Only for boards that were not down before
    /// the request, so a board that stays unreachable is not retried on every paint.
    fn retry_new_disconnects(&mut self, down_before: &[DeviceId]) {
        let mut slots: Vec<usize> = Vec::new();
        for dev in &self.devices {
            let Some(live) = dev.live.as_ref() else {
                continue;
            };
            if dev.status == DeviceStatus::Disconnected
                && !down_before.contains(&dev.id)
                && !slots.contains(&live.slot)
            {
                slots.push(live.slot);
            }
        }
        for slot in slots {
            if !self.pending.iter().any(|p| p.slot == slot) {
                self.schedule_retry(slot, 0);
            }
        }
    }

    fn retry_due(&mut self) {
        let now = Instant::now();
        let due: Vec<(usize, u32)> = self
            .pending
            .iter()
            .filter(|p| p.due <= now)
            .map(|p| (p.slot, p.attempt))
            .collect();
        for (slot, attempt) in due {
            self.refresh_slot(slot, attempt);
        }
        self.publish_changes();
    }

    /// Loads the slot's provider when a board of its vendor is plugged in, then makes the device table match what
    /// the provider lists. `attempt` counts the retries so far.
    fn refresh_slot(&mut self, slot: usize, attempt: u32) {
        // A write may have found a board gone with no round since, and this can bring it back before one. A round
        // now: with no board left, the sleep mode has the light full, and so is the frame kept for the board.
        let gone = |d: &Device| d.live.as_ref().is_some_and(|l| l.slot == slot) && !d.connected();
        if self.devices.iter().any(gone) {
            self.reconcile();
        }
        self.pending.retain(|p| p.slot != slot);
        let loaded = matches!(self.slots[slot].state, SlotState::Loaded(_));
        if !loaded && self.present(slot) == 0 {
            self.sync_placeholders(slot, None);
            return;
        }
        // A provider whose library is being replaced stays unloaded until its `ReloadProvider`.
        if !loaded && self.slots[slot].held.is_none() {
            let factory = self.slots[slot].brand.factory;
            self.slots[slot].state = load(factory, self.installs.as_ref(), self.hid);
        }
        let brand = self.slots[slot].brand;
        let factory = brand.factory;
        let present = self.present(slot);
        let unavailable = match &mut self.slots[slot].state {
            SlotState::Loaded(provider) => {
                // A rescan resets every board's lighting for a moment: skip it when the SDK already lists as many
                // boards as USB shows (a board only changed its PID, say).
                let listed = provider.devices().map_or(0, |list| list.len());
                if listed + provider.refused().len() != present {
                    match provider.rescan() {
                        Ok(()) | Err(ProviderError::Disconnected) => {}
                        Err(e) => log::warn!("{}: rescan failed: {e}", factory.id()),
                    }
                }
                if let Err(e) = devices::sync_provider(
                    &mut self.devices,
                    slot,
                    brand,
                    provider.as_mut(),
                    self.store.file(),
                ) {
                    log::warn!("{}: {e}", factory.id());
                }
                let refused = provider.refused();
                self.sync_refused(factory.id(), refused);
                None
            }
            SlotState::Unavailable(status) => Some(status.clone()),
            SlotState::Unloaded => None,
        };
        self.sync_placeholders(slot, unavailable);
        if matches!(self.slots[slot].state, SlotState::Loaded(_)) {
            self.schedule_retry(slot, attempt);
        }
    }

    /// Asks again soon when the provider lists a different number of boards than USB shows.
    fn schedule_retry(&mut self, slot: usize, attempt: u32) {
        let factory = self.slots[slot].brand.factory;
        let listed = self
            .devices
            .iter()
            .filter(|d| d.connected() && d.live.as_ref().is_some_and(|l| l.slot == slot))
            .count();
        // A board that is left alone is one that is there: nothing to ask again.
        let refused = self
            .devices
            .iter()
            .filter(|d| d.provider == factory.id() && d.refused())
            .count();
        if listed + refused == self.present(slot) {
            return;
        }
        if attempt >= self.retry.max {
            log::warn!(
                "{}: USB shows {} board(s) but {listed} can be lit; giving up until the next USB event",
                self.slots[slot].brand.factory.id(),
                self.present(slot)
            );
            return;
        }
        self.pending.push(Pending {
            slot,
            due: Instant::now() + self.retry.delay,
            attempt: attempt + 1,
        });
    }

    /// Keeps one entry per board of the provider `id` that is left alone, and none for one that left.
    fn sync_refused(&mut self, id: &'static str, refused: Vec<RefusedBoard>) {
        let mut i = 0;
        while i < self.devices.len() {
            let d = &self.devices[i];
            if d.provider == id && d.refused() && !refused.iter().any(|r| r.id == d.id) {
                let gone = self.devices.remove(i);
                self.bus.push(Event::DeviceRemoved(gone.id));
            } else {
                i += 1;
            }
        }
        for board in refused {
            let status = DeviceStatus::Refused(board.why);
            match self.devices.iter_mut().find(|d| d.id == board.id) {
                Some(d) => d.status = status,
                None => self.devices.push(Device {
                    id: board.id,
                    provider: id,
                    name: board.name,
                    usb: board.usb,
                    status,
                    live: None,
                    placeholder: false,
                    published: None,
                    offer: None,
                    wrote: None,
                }),
            }
        }
    }

    /// Keeps one entry per plugged-in board type whose SDK is unavailable (`Some(status)`), and none otherwise.
    fn sync_placeholders(&mut self, slot: usize, unavailable: Option<DeviceStatus>) {
        let factory = self.slots[slot].brand.factory;
        let offer = catalog::offer(&self.catalog, factory.id());
        // One entry per board type, under the id a ready board of it would report.
        let mut wanted: Vec<(u16, u16)> = Vec::new();
        if unavailable.is_some() {
            for u in self.usb.iter().filter(|&&u| matches_usb(factory, u)) {
                let usb = factory.base_usb(u.vid, u.pid);
                if !wanted.contains(&usb) {
                    wanted.push(usb);
                }
            }
        }
        let mut i = 0;
        while i < self.devices.len() {
            let d = &self.devices[i];
            if d.placeholder && d.provider == factory.id() && !wanted.contains(&d.usb) {
                let gone = self.devices.remove(i);
                self.bus.push(Event::DeviceRemoved(gone.id));
            } else {
                i += 1;
            }
        }
        let Some(status) = unavailable else { return };
        for usb in wanted {
            let id = DeviceId(format!("{}:{:04x}:{:04x}:usb", factory.id(), usb.0, usb.1));
            match self.devices.iter_mut().find(|d| d.id == id) {
                Some(d) => {
                    d.status = status.clone();
                    d.offer = offer_for(&status, &offer);
                }
                None => self.devices.push(Device {
                    name: format!("{} device {:04x}:{:04x}", factory.name(), usb.0, usb.1),
                    id,
                    provider: factory.id(),
                    usb,
                    status: status.clone(),
                    live: None,
                    placeholder: true,
                    published: None,
                    offer: offer_for(&status, &offer),
                    wrote: None,
                }),
            }
        }
    }
}

fn matches_usb(factory: &dyn ProviderFactory, id: UsbId) -> bool {
    factory
        .usb_matches()
        .iter()
        .any(|m| m.matches(id.vid, id.pid))
}

/// The offer a placeholder carries: only while its SDK is missing.
fn offer_for(status: &DeviceStatus, offer: &Option<SdkOffer>) -> Option<SdkOffer> {
    (*status == DeviceStatus::SdkMissing)
        .then(|| offer.clone())
        .flatten()
}

/// The state of a slot after [`load_provider`].
fn load(
    factory: &dyn ProviderFactory,
    installs: Option<&catalog::Installs>,
    hid: &'static dyn HidBus,
) -> SlotState {
    match load_provider(factory, installs, hid) {
        Ok(provider) => SlotState::Loaded(provider),
        Err(ProviderError::NotInstalled) => SlotState::Unavailable(DeviceStatus::SdkMissing),
        Err(e) => SlotState::Unavailable(DeviceStatus::Error(e.to_string())),
    }
}

/// Starts a provider with the factory's own library if it names one, else what `installed.json` lists, else none:
/// only the factory knows whether its brand needs one. It checks the file's hash against the entry's (or the
/// override's) as it loads.
fn load_provider(
    factory: &dyn ProviderFactory,
    installs: Option<&catalog::Installs>,
    hid: &'static dyn HidBus,
) -> Result<Box<dyn Provider>, ProviderError> {
    let library = factory
        .library_override()
        .or_else(|| installs.and_then(|i| i.resolve(factory.id())));
    let provider = factory
        .load(library.as_ref(), hid)
        .inspect_err(|e| match e {
            ProviderError::NotInstalled if library.is_none() => {
                log::info!("{}: no vendor library installed", factory.id());
            }
            ProviderError::NotInstalled => {}
            e => log::error!("{}: {e}", factory.id()),
        })?;
    match library {
        Some(library) => log::info!("{}: loaded {}", factory.id(), library.path.display()),
        None => log::info!("{}: loaded", factory.id()),
    }
    Ok(provider)
}
