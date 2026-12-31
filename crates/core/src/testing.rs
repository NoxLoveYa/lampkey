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
    hid::{
        AnswerBy, BoardId, HidAsking, HidBoard, HidBus, HidLink, HidPort, HidTurns, LightHid,
        SendBy,
    },
    hid_provider::{HidBrand, HidProvider},
    input::KeyInterface,
    layout::Layout,
    provider::{
        DeviceId, DeviceInfo, LibraryRef, Provider, ProviderError, ProviderFactory, UsbMatch,
    },
};

/// Takes one report as the board does: changes `board` where the report changes the keyboard, and gives the report
/// it answers with, if it does: its next input report, or, where it answers by feature report ([`AnswerBy`]), what
/// that report holds from now on. The report taken is filled up to the length of its interface. The stand-in is as
/// slow as a board may be to answer by feature report: before the new answer, that report gives the question, where
/// it went as a feature report, and then what it held before.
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
    /// The reports that reached it, and how many of them were no question.
    log: Vec<Vec<u8>>,
    sent: usize,
    /// Its feature report: the last answer it made, also over links.
    feature: Vec<u8>,
    /// How often it was lent.
    turns: usize,
}

struct State<S> {
    plugged: Vec<Plugged<S>>,
    arrivals: u64,
    /// Whether the system says when a board arrived.
    timed: bool,
}

/// A [`HidBus`] of stand-in keyboards, each in a port with a name. It keeps what `platform` keeps: only listed ids, one
/// link to a board, reports of the interface's length, nothing more on a link that failed, and a board that was late
/// stays shut until it is plugged in again. It has no clock: no answer takes time, and a turn has no limit.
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
            log: Vec::new(),
            sent: 0,
            feature: Vec::new(),
            turns: 0,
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

    /// The board's feature report holds `answer`, as after an earlier question.
    fn hold(&self, port: &str, answer: Vec<u8>) {
        self.at(port, |p| p.feature = answer);
    }

    pub fn hide(&self, port: &str, hidden: bool) {
        self.at(port, |p| p.hidden = hidden);
    }

    /// How many reports reached the board since it was plugged in: questions and others.
    pub fn reports(&self, port: &str) -> usize {
        self.at(port, |p| p.log.len())
    }

    /// Those reports, in their order, each filled up to its length.
    pub fn log(&self, port: &str) -> Vec<Vec<u8>> {
        self.at(port, |p| p.log.clone())
    }

    /// How often it was lent since it was plugged in: each turn has one limit of time on a real board.
    pub fn turns(&self, port: &str) -> usize {
        self.at(port, |p| p.turns)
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
            answer: hid.answer,
            echoes: hid.send == SendBy::Feature,
            feature: hid.hid.feature_report.into(),
            take: self.take,
            dead: false,
        })))
    }
}

struct Link<S> {
    state: Arc<Mutex<State<S>>>,
    plug: u64,
    length: usize,
    answer: AnswerBy,
    /// Reports go as feature reports, so that report holds a question until the board has answered it.
    echoes: bool,
    /// The length of a feature report.
    feature: usize,
    take: Take<S>,
    dead: bool,
}

impl<S> Link<S> {
    /// Sends one report and gives what reading for a reply finds, one read after another.
    fn report(&mut self, report: &[u8], sent: bool) -> io::Result<Vec<Vec<u8>>> {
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
        plugged.sent += usize::from(sent);
        let answer = (self.take)(&mut plugged.board, &filled);
        plugged.log.push(filled.clone());
        if self.answer == AnswerBy::Input {
            return Ok(answer.into_iter().collect());
        }
        plugged.feature.resize(self.feature, 0);
        let before = plugged.feature.clone();
        if let Some(answer) = answer {
            plugged.feature = answer;
            plugged.feature.resize(self.feature, 0);
        }
        let question = self.echoes.then_some(filled);
        let reads = question
            .into_iter()
            .chain([before, plugged.feature.clone()]);
        Ok(reads.collect())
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
        let mut state = lock(&self.state);
        if let Some(plugged) = state.plugged.iter_mut().find(|p| p.plug == self.plug) {
            plugged.turns += 1;
        }
        drop(state);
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
        let reads = self.report(question, false)?;
        Ok(reads.into_iter().find(|report| is_answer(report)))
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
    /// The keyboard with a firmware the brand knows, showing its own light: not the brand's default, or a brand that
    /// loses it goes unseen.
    pub known: S,
    /// The same with a firmware the brand never saw.
    pub unknown: S,
    /// `known` showing another light of its own, as its owner may choose on another PC.
    pub other: S,
    /// All of the keyboard that the reports change is in `S`: what the brand writes must show there, or nothing is
    /// proved. `S` is what the keyboard holds, not a history of reports: the same frame twice leaves it the same, and
    /// where setting a mode of light clears what was shown, it does so here too.
    pub take: Take<S>,
    /// Whether a report, the report id in front, sets the mode of light, which a board may save: the brand is held to
    /// setting it once, not with every frame. Those it sends, taken by `known`, are also what the board comes back with
    /// when it was unplugged while lit. `|_| false` for a board whose light needs no mode.
    pub sets_mode: fn(&[u8]) -> bool,
}

/// The frames the rules light a board with: one colour that no board has as its own, and another.
const LIT: Rgb = Rgb::new(0x12, 0x34, 0x56);
const OTHER: Rgb = Rgb::new(0x65, 0x43, 0x21);
/// How many frames go by in which the mode must not be set again: more than a brand is likely to count before it
/// does something anew.
const FRAMES: usize = 64;

struct Rig<H: HidBrand, S: 'static> {
    provider: HidProvider<H>,
    bus: &'static StandBus<S>,
    known: S,
    sets_mode: fn(&[u8]) -> bool,
    /// The plain grid of the matrix of the last keyboard it listed.
    layout: Layout,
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
            sets_mode: stand.sets_mode,
            layout: Layout::generic_grid(1, 1),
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
        keyboard
    }

    fn light(&mut self, id: &DeviceId, color: Rgb) -> Result<(), ProviderError> {
        let frame = vec![color; self.layout.keys.len()];
        self.provider.write_frame(id, &self.layout, &frame)
    }

    fn lit(&mut self, id: &DeviceId) {
        self.light(id, LIT).expect("the frame goes to the keyboard");
        assert_ne!(
            self.bus.board(PORT),
            self.known,
            "a frame changed nothing on the stand-in: it must take what the brand sends"
        );
    }

    fn mode_sets(&self) -> usize {
        let log = self.bus.log(PORT);
        log.iter().filter(|r| (self.sets_mode)(r)).count()
    }

    /// Unplugged, seen gone, and plugged in again as `board`.
    fn replug(&mut self, usb: (u16, u16), id: &DeviceId, board: &S) {
        self.bus.unplug(PORT);
        assert!(self.provider.devices().expect("the list").is_empty());
        assert!(self.light(id, LIT).is_err(), "an unplugged one is lit");
        self.bus.plug(PORT, usb, board.clone());
        assert_eq!(&self.keyboard().id, id, "another id after a replug");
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
    assert_ne!(stand.other, stand.known, "`other` has another light");

    // A keyboard the brand knows.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.own_light("after it was greeted: the brand wrote to it before it knew it");
    let short = vec![LIT; rig.layout.keys.len() - 1];
    let short = rig.provider.write_frame(&id, &rig.layout, &short);
    assert!(
        matches!(short, Err(ProviderError::FrameSize { .. })),
        "a frame of the wrong size was taken: {short:?}"
    );
    rig.provider.restore(&id).expect("nothing to put back");
    assert_eq!(rig.bus.sent(PORT), 0, "it was written before any frame");
    rig.provider.start(&id).expect("it is readied for a frame");
    rig.provider.restore(&id).expect("its own light goes back");
    rig.own_light("after a start that no frame followed");
    rig.lit(&id);
    let shown = rig.bus.board(PORT);
    let sets = rig.mode_sets();
    for n in 0..FRAMES {
        let color = if n % 2 == 0 { OTHER } else { LIT };
        rig.light(&id, color)
            .expect("the frame goes to the keyboard");
    }
    assert_eq!(
        rig.mode_sets(),
        sets,
        "the mode of light was set again with a later frame: set it in start"
    );
    rig.provider.restore(&id).expect("its own light goes back");
    rig.own_light("after restore");
    rig.lit(&id);
    assert_eq!(
        rig.bus.board(PORT),
        shown,
        "the same frame shows something else after restore: what start readies or forgets is missing"
    );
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
    rig.replug(stand.usb, &id, &stand.known);
    rig.own_light("after a replug: the look wrote to it");
    rig.lit(&id);
    rig.provider.release();
    rig.own_light("after a replug and release");

    // A report that fails: nothing more until it was greeted again, and then its own light is still known.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.lit(&id);
    let shown = rig.bus.board(PORT);
    rig.bus.fault(PORT, Fault::Error);
    let failed = rig.light(&id, OTHER);
    assert!(matches!(failed, Err(ProviderError::Disconnected)));
    rig.bus.fault(PORT, Fault::None);
    let reports = rig.bus.reports(PORT);
    let shut = rig.light(&id, LIT);
    assert!(matches!(shut, Err(ProviderError::Disconnected)));
    assert!(matches!(
        rig.provider.restore(&id),
        Err(ProviderError::Disconnected)
    ));
    assert_eq!(rig.bus.reports(PORT), reports, "written after an error");
    assert_eq!(rig.keyboard().id, id);
    rig.lit(&id);
    assert_eq!(
        rig.bus.board(PORT),
        shown,
        "the same frame shows something else on a new link: what start readies or forgets is missing"
    );
    rig.provider.restore(&id).expect("its own light goes back");
    rig.own_light("after a failed report: what was read of it then was taken for its own");

    // A report that is late.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.lit(&id);
    rig.bus.fault(PORT, Fault::Late);
    let late = rig.light(&id, OTHER);
    assert!(matches!(late, Err(ProviderError::Disconnected)));
    rig.bus.fault(PORT, Fault::None);
    let reports = rig.bus.reports(PORT);
    assert!(rig.provider.devices().expect("the list").is_empty());
    rig.provider.release();
    assert_eq!(
        rig.bus.reports(PORT),
        reports,
        "written after a missed deadline"
    );

    // The PC slept: the keyboard may have lost all it was sent, and nothing says so.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.lit(&id);
    let shown = rig.bus.board(PORT);
    let sets = rig.mode_sets();
    rig.bus.change(PORT, |board| *board = stand.known.clone());
    rig.provider.forget_sent();
    rig.light(&id, LIT).expect("the frame goes to the keyboard");
    assert_eq!(
        rig.bus.board(PORT),
        shown,
        "the same frame shows something else after a system sleep: what start readies or forgets is missing"
    );
    for _ in 0..FRAMES {
        rig.light(&id, LIT).expect("the frame goes to the keyboard");
    }
    assert!(
        rig.mode_sets() <= 2 * sets,
        "a system sleep set the mode of light more often than a new link does: set it in start"
    );
    rig.provider.restore(&id).expect("its own light goes back");
    rig.own_light("after a system sleep");

    // Unplugged while lit, and back with what it saved: the mode that was set, and nothing in its memory.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.lit(&id);
    let shown = rig.bus.board(PORT);
    let mut saved = stand.known.clone();
    for report in rig.bus.log(PORT).iter().filter(|r| (stand.sets_mode)(r)) {
        (stand.take)(&mut saved, report);
    }
    rig.replug(stand.usb, &id, &saved);
    rig.provider.restore(&id).expect("its own light goes back");
    rig.own_light(
        "after it was unplugged while lit: a greet that finds the mode start sets says InOurMode, and takes its own \
         light from before",
    );
    rig.lit(&id);
    assert_eq!(
        rig.bus.board(PORT),
        shown,
        "the same frame shows something else after a replug while lit: what start readies or forgets is missing, or \
         it took an older answer for the board"
    );
    rig.provider.release();
    rig.own_light("after a replug while lit and release");

    // The same, but its owner chose another light on another PC meanwhile: that one counts.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    let id = rig.keyboard().id;
    rig.lit(&id);
    rig.replug(stand.usb, &id, &stand.other);
    rig.known = stand.other.clone();
    rig.provider.restore(&id).expect("nothing to put back");
    rig.own_light(
        "that was chosen while it was away: InOurMode is only for a board found in the mode start sets",
    );
    rig.lit(&id);
    rig.provider.release();
    rig.own_light("that was chosen while it was away, after release");

    // Its feature report can still hold what it answered before its owner chose another light, to another program too.
    let mut rig = Rig::new(brand(), stand, &stand.known);
    rig.keyboard();
    for question in rig.bus.log(PORT) {
        let Some(older) = (stand.take)(&mut stand.other.clone(), &question) else {
            continue;
        };
        let mut rig = Rig::new(brand(), stand, &stand.known);
        rig.bus.hold(PORT, older);
        let id = rig.keyboard().id;
        rig.lit(&id);
        rig.provider.release();
        rig.own_light(
            "after an older answer was in its feature report: ask something else before what is given back",
        );
    }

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
