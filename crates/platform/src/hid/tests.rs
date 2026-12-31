//! The four guarantees, on a stand-in bus with a clock of its own.

use std::{
    io,
    panic::{self, AssertUnwindSafe},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use led_core::{
    AnswerBy, AppId, BoardId, HidAsking, HidBoard, HidBus, HidLight, HidLink, LightHid, SendBy,
    VendorHid,
};

use super::{
    claim::{Use, claim},
    gate::{Bus, Collection, Gate},
    link::Wire,
};
use crate::vendor_ask;

const BOARD: (u16, u16) = (0x1234, 0x0075);
/// The same model in another mode.
const OTHER: (u16, u16) = (0x1234, 0x0076);
const HID: LightHid = LightHid {
    hid: VendorHid {
        usage_page: 0xFF60,
        usage: 0x61,
        input_report: 33,
        feature_report: 65,
        boards: &[
            AppId {
                usb: BOARD,
                model: BOARD,
            },
            AppId {
                usb: OTHER,
                model: BOARD,
            },
        ],
    },
    send: SendBy::Feature,
    answer: AnswerBy::Input,
};
const FEATURE: LightHid = LightHid {
    answer: AnswerBy::Feature { after: ms(50) },
    ..HID
};
const OUTPUT: LightHid = LightHid {
    send: SendBy::Output { report: 9 },
    ..HID
};

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// A collection of the shape of [`HID`] and [`OUTPUT`]. Its path is no other test's: who has one is known to the whole
/// process.
fn collection(usb: (u16, u16), device: u32) -> Collection {
    static PATHS: AtomicUsize = AtomicUsize::new(0);
    Collection {
        // Padded: the order of the paths is the order the collections were made in.
        path: format!("stand-in-{:04}", PATHS.fetch_add(1, Ordering::Relaxed)),
        usb,
        usage_page: 0xFF60,
        usage: 0x61,
        input_report: 33,
        output_report: 9,
        feature_report: 65,
        device: Some(device),
        arrived: 1,
    }
}

#[derive(Default)]
struct State {
    devices: Vec<(u16, u16)>,
    collections: Vec<Collection>,
    /// How often the collections were looked at, and interfaces opened.
    looked: usize,
    opened: usize,
    now: Duration,
    /// How long a report takes to go.
    takes: Duration,
    /// A report does not go, with another error than a late one.
    fails: bool,
    /// An input report comes this long after it is waited for: none at `None`.
    reports: Option<Duration>,
    /// What went out: to which path, which way, and the bytes.
    sent: Vec<(String, SendBy, Vec<u8>)>,
    /// What each report was given.
    limits: Vec<Duration>,
    /// The feature report holds the new answer this long after a question, the one before until then: never at
    /// `None`.
    ready: Option<Duration>,
    /// When the last question went, and how long after it each read of the feature report was.
    asked: Duration,
    reads: Vec<Duration>,
    /// A read of the feature report takes longer than it is given.
    held: bool,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<State>>);

impl Fake {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn plug(&self, collection: &Collection) {
        let mut state = self.state();
        state.devices.push(collection.usb);
        state.collections.push(collection.clone());
    }

    fn unplug(&self, collection: &Collection) {
        let mut state = self.state();
        state.collections.retain(|c| c.path != collection.path);
        let at = state.devices.iter().position(|&d| d == collection.usb);
        state.devices.remove(at.unwrap());
    }

    fn sent(&self) -> usize {
        self.state().sent.len()
    }
}

struct FakeWire {
    fake: Fake,
    path: String,
    send: SendBy,
}

impl Wire for FakeWire {
    fn now(&self) -> Duration {
        self.fake.state().now
    }

    fn drain(&mut self, _: Duration) -> io::Result<()> {
        Ok(())
    }

    fn send(&mut self, report: &[u8], limit: Duration) -> io::Result<()> {
        let mut state = self.fake.state();
        state.limits.push(limit);
        if state.fails {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let takes = state.takes;
        state.now += takes.min(limit);
        if takes > limit {
            return Err(io::ErrorKind::TimedOut.into());
        }
        let sent = (self.path.clone(), self.send, report.to_vec());
        state.sent.push(sent);
        state.asked = state.now;
        Ok(())
    }

    fn receive(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>> {
        let mut state = self.fake.state();
        let report = state.reports.filter(|&after| after <= limit);
        state.now += report.unwrap_or(limit);
        Ok(report.map(|_| vec![7]))
    }

    fn feature(&mut self, id: u8, limit: Duration) -> io::Result<Vec<u8>> {
        let mut state = self.fake.state();
        if state.held {
            state.now += limit;
            return Err(io::ErrorKind::TimedOut.into());
        }
        let since = state.now - state.asked;
        state.reads.push(since);
        let new = state.ready.is_some_and(|after| after <= since);
        Ok(vec![id, u8::from(new)])
    }

    fn sleep(&mut self, time: Duration) {
        self.fake.state().now += time;
    }
}

impl Bus for Fake {
    type Wire = FakeWire;

    fn devices(&self) -> io::Result<Vec<(u16, u16)>> {
        Ok(self.state().devices.clone())
    }

    fn collections(&self, ids: &[(u16, u16)]) -> io::Result<Vec<Collection>> {
        let mut state = self.state();
        state.looked += 1;
        let all = state.collections.iter();
        Ok(all.filter(|c| ids.contains(&c.usb)).cloned().collect())
    }

    fn open(&self, collection: &Collection, send: SendBy) -> io::Result<FakeWire> {
        self.state().opened += 1;
        Ok(FakeWire {
            fake: self.clone(),
            path: collection.path.clone(),
            send,
        })
    }
}

/// The board that a brand would name for `collection`, whether or not it was listed.
fn board(collection: &Collection) -> HidBoard {
    HidBoard {
        app: AppId {
            usb: collection.usb,
            model: BOARD,
        },
        id: BoardId::new(&collection.path),
        arrived: collection.arrived,
    }
}

/// One board plugged in.
fn one() -> (Fake, Gate<Fake>, Collection) {
    let fake = Fake::default();
    let interface = collection(BOARD, 1);
    fake.plug(&interface);
    (fake.clone(), Gate::new(fake), interface)
}

fn open(gate: &Gate<Fake>, interface: &Collection) -> io::Result<HidAsking> {
    gate.open(&HID, &board(interface))
}

fn lit(gate: &Gate<Fake>, interface: &Collection) -> HidLight {
    open(gate, interface).unwrap().known()
}

fn kind<T>(result: io::Result<T>) -> Option<io::ErrorKind> {
    result.err().map(|e| e.kind())
}

/// A frame of `reports` reports, by a brand that goes on whatever each says.
fn frame(light: &mut HidLight, reports: usize) -> Option<io::ErrorKind> {
    kind(light.frame(|link: &mut dyn HidLink| {
        for _ in 0..reports {
            let _ = link.send(&[1]);
        }
        Ok(())
    }))
}

#[test]
fn only_a_listed_board_and_an_interface_of_the_exact_shape_are_opened() {
    let good = collection(BOARD, 1);
    let but = |change: fn(&mut Collection)| {
        let mut other = good.clone();
        change(&mut other);
        other
    };
    let cases = [
        // The bootloader of the same chip, and another vendor's board with the same product id.
        (HID, but(|c| c.usb = (0x1234, 0x2F00))),
        (HID, but(|c| c.usb = (0x31E3, 0x0075))),
        // The keyboard itself, and other collections of the vendor.
        (HID, but(|c| (c.usage_page, c.usage) = (1, 6))),
        (HID, but(|c| c.usage = 0x62)),
        (HID, but(|c| c.usage_page = 0xFF61)),
        (HID, but(|c| c.input_report = 65)),
        (HID, but(|c| c.feature_report = 33)),
        (OUTPUT, but(|c| c.output_report = 10)),
    ];
    for (hid, interface) in cases {
        let fake = Fake::default();
        fake.plug(&interface);
        let gate = Gate::new(fake.clone());
        assert_eq!(gate.boards(&hid).unwrap(), [], "{interface:?}");
        assert!(gate.open(&hid, &board(&interface)).is_err());
        assert_eq!(fake.state().opened, 0, "{interface:?}");
    }

    let fake = Fake::default();
    let gate = Gate::new(fake.clone());
    fake.plug(&collection((0x31E3, 0x1400), 2));
    assert_eq!(gate.boards(&HID).unwrap(), []);
    assert_eq!(fake.state().looked, 0, "no listed board, nothing to open");
    // How long an output report is says nothing when light goes by feature reports.
    fake.plug(&but(|c| c.output_report = 10));
    assert_eq!(gate.boards(&HID).unwrap(), [board(&good)]);
    assert!(open(&gate, &good).is_ok());
}

#[test]
fn an_id_has_as_many_interfaces_as_boards_one_to_each_or_none_is_opened() {
    let fake = Fake::default();
    let gate = Gate::new(fake.clone());
    let (a, b, other) = (
        collection(BOARD, 1),
        collection(BOARD, 2),
        collection(OTHER, 3),
    );
    fake.plug(&b);
    fake.plug(&other);
    fake.plug(&a);
    let listed = |gate: &Gate<Fake>| gate.boards(&HID).unwrap().len();
    assert_eq!(listed(&gate), 3);

    // One of the two shows no interface to write to: not even the other one is opened, another id still is.
    fake.state().collections.retain(|c| c.path != b.path);
    assert_eq!(gate.boards(&HID).unwrap(), [board(&other)]);
    assert!(open(&gate, &a).is_err(), "also as it was listed before");
    // As many interfaces as boards again, but both of one board.
    for device in [Some(1), None] {
        let mut second = b.clone();
        second.device = device;
        fake.state().collections.push(second);
        assert_eq!(listed(&gate), 1, "{device:?}");
        fake.state().collections.retain(|c| c.path != b.path);
    }
    // One board with two interfaces.
    fake.state().collections.push(b.clone());
    fake.state().devices.remove(0);
    assert_eq!(gate.boards(&HID).unwrap(), [board(&other)]);
    assert_eq!(fake.state().opened, 0);

    // A board that is left out has not left. One that did, or came back since, is not there as it was.
    let there = |was: &Collection| gate.still_there(&HID, &board(was)).unwrap();
    assert!(there(&a));
    fake.state().collections[0].arrived += 1;
    let later = fake.state().collections[0].path.clone();
    assert_eq!(there(&a), later != a.path);
    fake.state().collections.retain(|c| c.path != a.path);
    assert!(!there(&a));
}

#[test]
fn two_boards_of_one_model_stay_apart() {
    let fake = Fake::default();
    let gate = Gate::new(fake.clone());
    let (a, b) = (collection(BOARD, 1), collection(BOARD, 2));
    fake.plug(&b);
    fake.plug(&a);
    let ids = gate.boards(&HID).unwrap();
    assert_eq!(ids, [board(&a), board(&b)], "in the order of their ids");
    assert_ne!(ids[0].id, ids[1].id);

    let mut first = gate.open(&HID, &ids[0]).unwrap().known();
    let mut second = gate.open(&HID, &ids[1]).unwrap().known();
    assert_eq!(frame(&mut second, 1), None);
    assert_eq!(frame(&mut first, 1), None);
    let paths: Vec<_> = fake.state().sent.iter().map(|s| s.0.clone()).collect();
    assert_eq!(paths, [b.path.clone(), a.path.clone()]);

    fake.unplug(&a);
    assert_eq!(gate.boards(&HID).unwrap(), [board(&b)], "its id stays");
}

#[test]
fn a_late_report_ends_the_link_and_the_board_is_let_alone_until_it_is_plugged_in_again() {
    let (fake, gate, interface) = one();
    let mut light = lit(&gate, &interface);
    fake.state().takes = Duration::from_secs(3600);
    assert_eq!(frame(&mut light, 1), Some(io::ErrorKind::BrokenPipe));
    assert_eq!(fake.state().limits, [ms(200)]);
    assert_eq!(fake.state().now, ms(200));

    // The board answers again: nothing more goes to it, neither on this link nor on a new one.
    fake.state().takes = Duration::ZERO;
    assert_eq!(frame(&mut light, 1), Some(io::ErrorKind::BrokenPipe));
    drop(light);
    assert_eq!(gate.boards(&HID).unwrap().len(), 1, "it is there");
    assert_eq!(kind(open(&gate, &interface)), Some(io::ErrorKind::TimedOut));
    assert_eq!((fake.sent(), fake.state().opened), (0, 1));

    // Its interface not being seen for a while is not the board leaving.
    let shown = std::mem::take(&mut fake.state().collections);
    assert_eq!(gate.boards(&HID).unwrap(), []);
    fake.state().collections = shown;
    assert!(open(&gate, &interface).is_err());

    // Seen gone and back.
    fake.unplug(&interface);
    assert_eq!(gate.boards(&HID).unwrap(), []);
    fake.plug(&interface);
    let mut light = lit(&gate, &interface);
    assert_eq!(frame(&mut light, 1), None);

    // Gone and back between two looks: it arrived later.
    fake.state().takes = Duration::from_secs(3600);
    frame(&mut light, 1);
    drop(light);
    assert!(open(&gate, &interface).is_err());
    fake.state().collections[0].arrived += 1;
    assert!(open(&gate, &interface).is_ok());
}

#[test]
fn the_reports_of_a_frame_share_its_time() {
    let (fake, gate, interface) = one();
    let mut light = lit(&gate, &interface);
    fake.state().takes = ms(150);
    // Three fit, each time anew.
    assert_eq!(frame(&mut light, 3), None);
    assert_eq!(frame(&mut light, 3), None);
    fake.state().limits.clear();
    let start = fake.state().now;
    assert_eq!(frame(&mut light, 10), Some(io::ErrorKind::BrokenPipe));
    // The fourth gets what is left of the frame, and the rest does not go.
    assert_eq!(fake.state().limits, [ms(200), ms(200), ms(200), ms(50)]);
    assert_eq!(fake.state().now - start, ms(500));
    assert_eq!(fake.sent(), 9);
    drop(light);
    assert!(open(&gate, &interface).is_err());

    // Time that ran out between two reports is a miss as well, and the next one is not sent at all.
    let (fake, gate, interface) = one();
    fake.state().takes = ms(100);
    let mut light = lit(&gate, &interface);
    assert_eq!(frame(&mut light, 6), Some(io::ErrorKind::BrokenPipe));
    assert_eq!(fake.state().limits.len(), 5);
}

#[test]
fn a_question_without_an_answer_is_a_miss_also_amid_other_reports() {
    for reports in [None, Some(ms(1))] {
        let (fake, gate, interface) = one();
        fake.state().reports = reports;
        let mut asking = open(&gate, &interface).unwrap();
        let asked = asking.ask(|port| port.ask(&[1], &|_| false));
        assert_eq!(kind(asked), Some(io::ErrorKind::TimedOut), "{reports:?}");
        assert_eq!(fake.state().now, ms(500), "{reports:?}");
        drop(asking);
        assert!(open(&gate, &interface).is_err(), "{reports:?}");
    }

    let (fake, gate, interface) = one();
    fake.state().reports = Some(ms(1));
    let mut asking = open(&gate, &interface).unwrap();
    let answer = asking.ask(|port| port.ask(&[1], &|r| r == [7]));
    assert_eq!(answer.unwrap(), [7]);
    assert_eq!(frame(&mut asking.known(), 1), None);
}

#[test]
fn a_feature_answer_is_read_after_its_time_and_again_while_it_is_the_one_before() {
    let is_new = |report: &[u8]| report[1] == 1;
    let asked = |fake: &Fake, gate: &Gate<Fake>, interface: &Collection, ready| {
        fake.state().ready = ready;
        let mut asking = gate.open(&FEATURE, &board(interface)).unwrap();
        let answer = asking.ask(|port| port.ask(&[5, 9], &is_new));
        (answer, asking)
    };
    let (fake, gate, interface) = one();
    let (answer, _asking) = asked(&fake, &gate, &interface, Some(ms(75)));
    assert_eq!(answer.unwrap(), [5, 1], "the report of the question's id");
    assert_eq!(fake.state().reads, [ms(50), ms(60), ms(70), ms(80)]);

    // Never the new one: a miss as the turn ends.
    let (fake, gate, interface) = one();
    let (answer, asking) = asked(&fake, &gate, &interface, None);
    assert_eq!(kind(answer), Some(io::ErrorKind::TimedOut));
    assert_eq!(fake.state().now, ms(500));
    drop(asking);
    assert!(open(&gate, &interface).is_err());

    // A question that may go unanswered gives up after its own time, and the link goes on.
    let (fake, gate, interface) = one();
    let mut light = gate.open(&FEATURE, &board(&interface)).unwrap().known();
    let unanswered = light.frame(|link| link.try_ask(&[5, 9], &is_new));
    assert_eq!((unanswered.unwrap(), fake.state().now), (None, ms(200)));
    assert_eq!(frame(&mut light, 1), None);

    // A read that does not end in its time is a miss, whatever the question.
    fake.state().held = true;
    let late = light.frame(|link| link.try_ask(&[5, 9], &is_new));
    assert_eq!(kind(late), Some(io::ErrorKind::TimedOut));
    drop(light);
    assert!(open(&gate, &interface).is_err());
}

#[test]
fn a_question_that_may_go_unanswered_leaves_the_link_and_keeps_to_the_turn() {
    let (fake, gate, interface) = one();
    let mut light = lit(&gate, &interface);
    let unanswered = light.frame(|link| link.try_ask(&[1], &|_| true));
    assert_eq!((unanswered.unwrap(), fake.state().now), (None, ms(200)));
    assert_eq!(frame(&mut light, 1), None);

    // Amid other reports as well, each at once.
    fake.state().reports = Some(ms(1));
    let start = fake.state().now;
    let other = light.frame(|link| link.try_ask(&[1], &|_| false));
    assert_eq!((other.unwrap(), fake.state().now - start), (None, ms(200)));
    fake.state().reports = None;

    // Three of them are more than a turn has: the board is late.
    let third = light.frame(|link| {
        link.try_ask(&[1], &|_| true)?;
        link.try_ask(&[1], &|_| true)?;
        link.try_ask(&[1], &|_| true)?;
        link.send(&[1])
    });
    assert_eq!(kind(third), Some(io::ErrorKind::TimedOut));
    drop(light);
    assert!(open(&gate, &interface).is_err());
}

#[test]
fn a_failed_report_ends_the_link_and_one_too_long_is_not_sent() {
    let (fake, gate, interface) = one();
    let mut light = lit(&gate, &interface);
    let long = light.frame(|link| link.send(&[0; 66]));
    assert_eq!(kind(long), Some(io::ErrorKind::InvalidInput));
    assert_eq!(fake.sent(), 0);
    assert_eq!(frame(&mut light, 1), None, "a mistake, not a failed board");

    fake.state().fails = true;
    let failed = light.frame(|link| link.send(&[1]));
    assert_eq!(kind(failed), Some(io::ErrorKind::NotConnected));
    fake.state().fails = false;
    assert_eq!(frame(&mut light, 1), Some(io::ErrorKind::BrokenPipe));
    drop(light);
    assert!(open(&gate, &interface).is_ok(), "no deadline was missed");
}

#[test]
fn reports_are_filled_up_and_go_the_way_the_interface_is_said_to_take_them() {
    for (hid, length) in [(HID, 65), (OUTPUT, 9)] {
        let (fake, gate, interface) = one();
        fake.state().reports = Some(ms(1));
        let mut asking = gate.open(&hid, &board(&interface)).unwrap();
        asking.ask(|port| port.ask(&[5, 1], &|_| true)).unwrap();
        let mut light = asking.known();
        light.frame(|link| link.send(&[5, 2])).unwrap();
        let sent: Vec<_> = fake
            .state()
            .sent
            .iter()
            .map(|(_, way, report)| (*way, report.len(), report[..3].to_vec()))
            .collect();
        let question = (hid.send, length, vec![5, 1, 0]);
        assert_eq!(sent, [question, (hid.send, length, vec![5, 2, 0])]);
    }
}

/// The same interface to `vendor_ask`, which looks at who has it while it has it itself.
struct Asked(String, AtomicBool);

struct Silent;

impl vendor_ask::Wire for Silent {
    fn now(&self) -> Duration {
        Duration::ZERO
    }

    fn drain(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn send(&mut self, _: &[u8], _: Duration) -> io::Result<()> {
        Ok(())
    }

    fn receive(&mut self, _: Duration) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
}

impl vendor_ask::Bus for Asked {
    type Wire = Silent;

    fn devices(&self) -> io::Result<Vec<(u16, u16)>> {
        Ok(vec![BOARD])
    }

    fn collections(&self, _: &[(u16, u16)]) -> io::Result<Vec<vendor_ask::Collection>> {
        Ok(vec![vendor_ask::Collection {
            path: self.0.to_ascii_uppercase(),
            usb: BOARD,
            usage_page: HID.hid.usage_page,
            usage: HID.hid.usage,
            input_report: HID.hid.input_report,
            feature_report: HID.hid.feature_report,
        }])
    }

    fn open(&self, _: &vendor_ask::Collection) -> io::Result<Silent> {
        self.1.store(true, Ordering::SeqCst);
        assert!(claim(&self.0, Use::Light).is_err(), "it is being asked");
        Ok(Silent)
    }
}

/// An exchange of questions on the interface at `path`, and whether it got as far as opening it.
fn ask(path: &str) -> (Option<io::ErrorKind>, bool) {
    let bus = Asked(path.into(), AtomicBool::new(false));
    let asked = vendor_ask::exchange(
        &bus,
        &mut vendor_ask::Unsettled::default(),
        &HID.hid,
        BOARD,
        &AtomicBool::new(false),
        |_| Ok(()),
    );
    (kind(asked), bus.1.load(Ordering::SeqCst))
}

#[test]
fn an_interface_open_for_light_has_one_writer_until_the_link_is_gone() {
    let (fake, gate, interface) = one();
    let busy = Some(io::ErrorKind::ResourceBusy);
    let free = |path: &str| claim(path, Use::Light).is_ok();

    let asking = open(&gate, &interface).unwrap();
    assert_eq!(kind(open(&gate, &interface)), busy);
    assert_eq!(fake.state().opened, 1, "refused before it is opened");
    assert_eq!(ask(&interface.path), (busy, false));
    drop(asking);
    assert_eq!(ask(&interface.path), (None, true));

    let light = lit(&gate, &interface);
    assert_eq!(ask(&interface.path), (busy, false));
    drop(light);
    assert!(free(&interface.path));

    let mut light = lit(&gate, &interface);
    let panicked = panic::catch_unwind(AssertUnwindSafe(move || {
        let _ = light.frame(|_| -> io::Result<()> { panic!("the brand's own") });
    }));
    assert!(panicked.is_err());
    assert!(free(&interface.path));

    fake.state().takes = Duration::from_secs(3600);
    let mut light = lit(&gate, &interface);
    frame(&mut light, 1);
    drop(light);
    assert!(free(&interface.path));
}
