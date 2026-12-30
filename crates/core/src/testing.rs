//! For the tests of a brand without a vendor library: a bus with stand-in keyboards ([`StandBus`]) and the rules every
//! such brand is held to ([`hid_rules`]). A brand's crate turns the feature `testing` of this crate on for its tests
//! only, so none of this is in the program. [`NamedBrand`] is for the tests of what names brands.

use std::{
    fmt::Debug,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use crate::{
    brand::{Brand, Layouts},
    color::Rgb,
    hid::{BoardId, HidAsking, HidBoard, HidBus, HidLink, HidPort, HidTurns, LightHid, SendBy},
    hid_provider::{HidBrand, HidProvider},
    input::KeyInterface,
    layout::Layout,
    provider::{
        DeviceId, DeviceInfo, LibraryRef, Provider, ProviderError, ProviderFactory, UsbMatch,
    },
};

/// Takes one report as the board does: changes `board` where the report changes the keyboard, and gives the input
/// report it answers with, if it does. The report is filled up to the length of its interface.
pub type Take<S> = fn(&mut S, &[u8]) -> Option<Vec<u8>>;

/// What goes wrong with the reports to a board, from now on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    None,
    /// Reports do not go.
    Error,
    /// Reports are late: the board is let alone until it is plugged in again.
    Late,
}

struct Plugged<S> {
    port: String,
    usb: (u16, u16),
    /// Which plug-in this is, for the links: a board plugged in later is another.
    plug: u64,
    arrived: u64,
    board: S,
    fault: Fault,
    /// The bus leaves it out, although its interface is there.
    hidden: bool,
    open: bool,
    missed: bool,
    /// The reports that reached it: all of them, and those that were no question.
    asked: usize,
    sent: usize,
}

struct State<S> {
    plugged: Vec<Plugged<S>>,
    arrivals: u64,
    /// Whether the system says when a board arrived.
    timed: bool,
}

/// A [`HidBus`] of stand-in keyboards, each in a port with a name. It keeps what `platform` keeps: only listed ids, one
/// link to a board, reports of the interface's length, nothing more on a link that failed, and a board that was late
/// stays shut until it is plugged in again.
pub struct StandBus<S> {
    state: Arc<Mutex<State<S>>>,
    take: Take<S>,
}

fn lock<S>(state: &Mutex<State<S>>) -> MutexGuard<'_, State<S>> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<S: Clone + Send + 'static> StandBus<S> {
    /// Leaked, as a [`HidProvider`] holds its bus for good: fine in a test.
    pub fn leak(take: Take<S>) -> &'static Self {
        let state = State {
            plugged: Vec::new(),
            arrivals: 0,
            timed: true,
        };
        Box::leak(Box::new(Self {
            state: Arc::new(Mutex::new(state)),
            take,
        }))
    }

    /// Plugs `board` into `port`, which must be free.
    pub fn plug(&self, port: &str, usb: (u16, u16), board: S) {
        let mut state = lock(&self.state);
        assert!(
            state.plugged.iter().all(|p| p.port != port),
            "{port} is taken"
        );
        state.arrivals += 1;
        let number = state.arrivals;
        let arrived = if state.timed { number } else { 0 };
        state.plugged.push(Plugged {
            port: port.into(),
            usb,
            plug: number,
            arrived,
            board,
            fault: Fault::None,
            hidden: false,
            open: false,
            missed: false,
            asked: 0,
            sent: 0,
        });
    }

    pub fn unplug(&self, port: &str) {
        lock(&self.state).plugged.retain(|p| p.port != port);
    }

    /// The system does not say when a board arrived, from the next plug on.
    pub fn untimed(&self) {
        lock(&self.state).timed = false;
    }

    fn at<T>(&self, port: &str, read: impl FnOnce(&mut Plugged<S>) -> T) -> T {
        let mut state = lock(&self.state);
        let found = state.plugged.iter_mut().find(|p| p.port == port);
        read(found.unwrap_or_else(|| panic!("nothing is in {port}")))
    }

    /// The board in `port` as it is now.
    pub fn board(&self, port: &str) -> S {
        self.at(port, |p| p.board.clone())
    }

    pub fn change(&self, port: &str, change: impl FnOnce(&mut S)) {
        self.at(port, |p| change(&mut p.board));
    }

    pub fn fault(&self, port: &str, fault: Fault) {
        self.at(port, |p| p.fault = fault);
    }

    pub fn hide(&self, port: &str, hidden: bool) {
        self.at(port, |p| p.hidden = hidden);
    }

    /// How many reports reached the board since it was plugged in: questions and others.
    pub fn reports(&self, port: &str) -> usize {
        self.at(port, |p| p.asked + p.sent)
    }

    /// How many of them were sent as no question ([`HidLink::send`]).
    pub fn sent(&self, port: &str) -> usize {
        self.at(port, |p| p.sent)
    }
}

/// Whether `hid` lists the board's id and the board is not left out.
fn listed<S>(hid: &LightHid, p: &Plugged<S>) -> Option<HidBoard> {
    let app = hid.hid.boards.iter().find(|b| b.usb == p.usb)?;
    Some(HidBoard {
        app: *app,
        id: BoardId::new(&p.port),
        arrived: p.arrived,
    })
}

impl<S: Clone + Send + 'static> HidBus for StandBus<S> {
    fn boards(&self, hid: &LightHid) -> io::Result<Vec<HidBoard>> {
        let state = lock(&self.state);
        let shown = state.plugged.iter().filter(|p| !p.hidden);
        let mut boards: Vec<_> = shown.filter_map(|p| listed(hid, p)).collect();
        boards.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(boards)
    }

    fn still_there(&self, hid: &LightHid, board: &HidBoard) -> io::Result<bool> {
        let state = lock(&self.state);
        Ok(state
            .plugged
            .iter()
            .any(|p| listed(hid, p).as_ref() == Some(board)))
    }

    fn open(&self, hid: &LightHid, board: &HidBoard) -> io::Result<HidAsking> {
        let mut state = lock(&self.state);
        let plugged = state
            .plugged
            .iter_mut()
            .find(|p| !p.hidden && listed(hid, p).is_some_and(|b| b.id == board.id))
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        if plugged.missed {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if plugged.open {
            return Err(io::ErrorKind::ResourceBusy.into());
        }
        plugged.open = true;
        let length = match hid.send {
            SendBy::Feature => hid.hid.feature_report,
            SendBy::Output { report } => report,
        };
        Ok(HidAsking::new(Box::new(Link {
            state: self.state.clone(),
            plug: plugged.plug,
            length: length.into(),
            take: self.take,
            dead: false,
        })))
    }
}

struct Link<S> {
    state: Arc<Mutex<State<S>>>,
    plug: u64,
    length: usize,
    take: Take<S>,
    dead: bool,
}

impl<S> Link<S> {
    fn report(&mut self, report: &[u8], sent: bool) -> io::Result<Option<Vec<u8>>> {
        if self.dead {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if report.is_empty() || report.len() > self.length {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut filled = report.to_vec();
        filled.resize(self.length, 0);
        let mut state = lock(&self.state);
        let Some(plugged) = state.plugged.iter_mut().find(|p| p.plug == self.plug) else {
            self.dead = true;
            return Err(io::ErrorKind::NotConnected.into());
        };
        match plugged.fault {
            Fault::None => {}
            Fault::Error => {
                self.dead = true;
                return Err(io::ErrorKind::NotConnected.into());
            }
            Fault::Late => {
                self.dead = true;
                plugged.missed = true;
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        if sent {
            plugged.sent += 1;
        } else {
            plugged.asked += 1;
        }
        Ok((self.take)(&mut plugged.board, &filled))
    }
}

impl<S> Drop for Link<S> {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        if let Some(plugged) = state.plugged.iter_mut().find(|p| p.plug == self.plug) {
            plugged.open = false;
        }
    }
}

impl<S: Send> HidTurns for Link<S> {
    fn turn(&mut self, talk: &mut dyn FnMut(&mut dyn HidLink) -> io::Result<()>) -> io::Result<()> {
        if self.dead {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        match talk(self) {
            Ok(()) if self.dead => Err(io::ErrorKind::BrokenPipe.into()),
            done => done,
        }
    }
}

impl<S> HidPort for Link<S> {
    fn try_ask(
        &mut self,
        question: &[u8],
        is_answer: &dyn Fn(&[u8]) -> bool,
    ) -> io::Result<Option<Vec<u8>>> {
        self.answer(question, is_answer)
    }

    fn ask(&mut self, question: &[u8], is_answer: &dyn Fn(&[u8]) -> bool) -> io::Result<Vec<u8>> {
        match self.answer(question, is_answer)? {
            Some(answer) => Ok(answer),
            None => {
                self.dead = true;
                let mut state = lock(&self.state);
                if let Some(p) = state.plugged.iter_mut().find(|p| p.plug == self.plug) {
                    p.missed = true;
                }
                Err(io::ErrorKind::TimedOut.into())
            }
        }
    }
}

impl<S> Link<S> {
    fn answer(
        &mut self,
        question: &[u8],
        is_answer: &dyn Fn(&[u8]) -> bool,
    ) -> io::Result<Option<Vec<u8>>> {
        Ok(self.report(question, false)?.filter(|a| is_answer(a)))
    }
}

impl<S: Send> HidLink for Link<S> {
    fn send(&mut self, report: &[u8]) -> io::Result<()> {
        self.report(report, true).map(drop)
    }
}

/// What a brand gives [`hid_rules`]: its keyboard, as the reports find it.
pub struct StandIn<S> {
    /// The id it is plugged in with, one that the brand's `hid()` lists.
    pub usb: (u16, u16),
    /// The keyboard with a firmware the brand knows, showing its own light.
    pub known: S,
    /// The same with a firmware the brand never saw.
    pub unknown: S,
    /// All of the keyboard that the reports change is in `S`: what the brand writes must show there, or nothing is
    /// proved.
    pub take: Take<S>,
}

/// The frame the rules light a board with: one colour that no board has as its own.
const LIT: Rgb = Rgb::new(0x12, 0x34, 0x56);

struct Rig<H: HidBrand, S: 'static> {
    provider: HidProvider<H>,
    bus: &'static StandBus<S>,
    known: S,
    /// The plain grid of the matrix of the last keyboard it listed, and a frame for it.
    layout: Layout,
    frame: Vec<Rgb>,
}

const PORT: &str = "port";

impl<H: HidBrand, S: Clone + Debug + PartialEq + Send + 'static> Rig<H, S> {
    fn new(brand: H, stand: &StandIn<S>, board: &S) -> Self {
        let bus = StandBus::leak(stand.take);
        bus.plug(PORT, stand.usb, board.clone());
        Self {
            provider: HidProvider::new("test", "Test", brand, bus),
            bus,
            known: stand.known.clone(),
            layout: Layout::generic_grid(1, 1),
            frame: vec![LIT],
        }
    }

    /// The one keyboard, which the brand has to know.
    fn keyboard(&mut self) -> DeviceInfo {
        let mut list = self.provider.devices().expect("the list");
        assert_eq!(
            (list.len(), self.provider.refused().len()),
            (1, 0),
            "the brand did not take the known keyboard: its greeting failed or refused it"
        );
        let keyboard = list.remove(0);
        let (rows, cols) = self.provider.matrix(&keyboard.id).expect("a matrix");
        self.layout = Layout::generic_grid(rows, cols);
        self.frame = vec![LIT; self.layout.keys.len()];
        keyboard
    }

    fn light(&mut self, id: &DeviceId) -> Result<(), ProviderError> {
        self.provider.write_frame(id, &self.layout, &self.frame)
    }

    fn lit(&mut self, id: &DeviceId) {
        self.light(id).expect("the frame goes to the keyboard");
        assert_ne!(
            self.bus.board(PORT),
            self.known,
            "a frame changed nothing on the stand-in: it must take what the brand sends"
        );
    }

    fn own_light(&self, when: &str) {
        assert_eq!(
            self.bus.board(PORT),
            self.known,
            "the keyboard does not have its own light {when}"
        );
    }
}

/// Holds a brand to the rules of [`crate::hid_provider`] with `stand` as its keyboard, and panics at the first that
/// is not kept. It cannot show that the protocol is right: only the keyboard can.
pub fn hid_rules<H: HidBrand, S: Clone + Debug + PartialEq + Send + 'static>(
    brand: impl Fn() -> H,
    stand: &StandIn<S>,
) {
    // A keyboard the brand knows.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.own_light("after it was greeted: the brand wrote to it before it knew it");
    let short = &rig.frame[1..];
    let short = rig.provider.write_frame(&id, &rig.layout, short);
    assert!(
        matches!(short, Err(ProviderError::FrameSize { .. })),
        "a frame of the wrong size was taken: {short:?}"
    );
    rig.provider.restore(&id).expect("nothing to put back");
    assert_eq!(rig.bus.sent(PORT), 0, "it was written before any frame");
    rig.lit(&id);
    rig.provider.restore(&id).expect("its own light goes back");
    rig.own_light("after restore");
    rig.lit(&id);
    let Rig {
        provider,
        bus,
        known,
        ..
    } = rig;
    drop(provider);
    assert_eq!(
        bus.board(PORT),
        known,
        "the keyboard does not have its own light after the provider was dropped"
    );

    // Unplugged and plugged in again.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.lit(&id);
    rig.bus.unplug(PORT);
    assert!(rig.provider.devices().expect("the list").is_empty());
    assert!(rig.light(&id).is_err(), "an unplugged one is lit");
    rig.bus.plug(PORT, stand.usb, stand.known.clone());
    assert_eq!(rig.keyboard().id, id, "another id after a replug");
    rig.own_light("after a replug: the look wrote to it");
    rig.lit(&id);
    rig.provider.release();
    rig.own_light("after a replug and release");

    // A report that fails: nothing more until it was greeted again, and then its own light is still known.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.lit(&id);
    rig.bus.fault(PORT, Fault::Error);
    assert!(matches!(rig.light(&id), Err(ProviderError::Disconnected)));
    rig.bus.fault(PORT, Fault::None);
    let reports = rig.bus.reports(PORT);
    assert!(matches!(rig.light(&id), Err(ProviderError::Disconnected)));
    assert!(matches!(
        rig.provider.restore(&id),
        Err(ProviderError::Disconnected)
    ));
    assert_eq!(rig.bus.reports(PORT), reports, "written after an error");
    assert_eq!(rig.keyboard().id, id);
    rig.provider.restore(&id).expect("its own light goes back");
    rig.own_light("after a failed report: what was read of it then was taken for its own");

    // A report that is late.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.lit(&id);
    rig.bus.fault(PORT, Fault::Late);
    assert!(matches!(rig.light(&id), Err(ProviderError::Disconnected)));
    rig.bus.fault(PORT, Fault::None);
    let reports = rig.bus.reports(PORT);
    assert!(rig.provider.devices().expect("the list").is_empty());
    rig.provider.release();
    assert_eq!(
        rig.bus.reports(PORT),
        reports,
        "written after a missed deadline"
    );

    // A firmware the brand never saw.
    let mut rig = Rig::new(brand(), stand, &stand.unknown);
    let listed = rig.provider.devices().expect("the list");
    let refused = rig.provider.refused();
    assert!(
        listed.is_empty() && refused.len() == 1,
        "an unknown firmware was not refused: {} known, {} refused",
        listed.len(),
        refused.len()
    );
    let id = refused[0].id.clone();
    let grid = Layout::generic_grid(1, 1);
    assert!(rig.provider.write_frame(&id, &grid, &[LIT]).is_err());
    let _ = rig.provider.restore(&id);
    rig.provider.release();
    assert_eq!(rig.bus.sent(PORT), 0, "an unknown firmware was written");
    assert_eq!(
        rig.bus.board(PORT),
        stand.unknown,
        "a question changed a keyboard with an unknown firmware"
    );
}

/// A brand for what only names brands, the window's sentences and the site's list, to show that a new one is followed:
/// no keyboard, no layout file, and it never loads.
pub struct NamedBrand {
    pub id: &'static str,
    pub name: &'static str,
    /// Its keyboards tell of their keys.
    pub keys: bool,
}

impl NamedBrand {
    /// The brand as the registry would list it, with `folder` for its layout files.
    pub fn brand(&'static self, folder: &'static str) -> Brand {
        Brand {
            id: folder,
            factory: self,
            layouts: &NoLayouts,
        }
    }
}

struct NoLayouts;

impl Layouts for NoLayouts {
    fn get(&self, _: &str) -> Option<Layout> {
        None
    }

    fn each(&self, _: &mut dyn FnMut(&Layout)) {}
}

impl ProviderFactory for NamedBrand {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &'static str {
        self.name
    }

    fn usb_matches(&self) -> &'static [UsbMatch] {
        &[]
    }

    fn key_interface(&self) -> Option<KeyInterface> {
        self.keys.then_some(KeyInterface {
            usage_page: 0xFF00,
            keys_down: |_, _| None,
        })
    }

    fn load(
        &self,
        _: Option<&LibraryRef>,
        _: &'static dyn HidBus,
    ) -> Result<Box<dyn Provider>, ProviderError> {
        Err(ProviderError::NotInstalled)
    }
}
