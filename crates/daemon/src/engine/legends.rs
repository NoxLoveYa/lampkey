//! What stands on the keys where the user has set them to something else than their caps say, and the profile the
//! board is on, for the keyboard whose picture the window shows. Its board is asked for both when the window asks for
//! the labels, then every [`EVERY`] only which profile it is on (also as a key that switches it is let go), and for
//! both again when that is another one, or once more when a part of them failed.
//!
//! With the light for profiles on, every keyboard that can be asked is followed the same way, but on no timer and for
//! its keys alone, not the name and settings of its profile: asked once as it comes, then only as a key that switches
//! its profile is let go. Such a key that took the board to another profile has the key of that profile blink. A board
//! that neither a window shows nor that light follows is asked nothing, and what a board told is kept in memory only.
//! While the light is switched off the light for profiles is too: it follows no board and no key blinks.

use std::{
    collections::{BTreeMap, HashMap},
    mem,
    sync::mpsc::TryRecvError,
    time::{Duration, Instant},
};

use led_core::{
    BoardProfile, DeviceId, KeyId, KeyMap, KeySetup, KeyUse, Layout, Pending, device::Event,
    ipc::Response,
};
use platform::vendor_keys::key_from_usage;

use super::{
    Engine,
    devices::{Device, Live},
    fn_queries::EXPIRY,
};
use crate::client::Client;

pub type Labels = BTreeMap<KeyId, String>;

/// How often a shown board is asked which profile it is on.
pub const EVERY: Duration = Duration::from_secs(10);
/// A board may still tell the profile it is about to leave: after a key that switches it, with the light for profiles
/// on, it is asked again this often, and [`TRIES`] times, until it tells another one.
pub const AGAIN: Duration = Duration::from_millis(150);
pub const TRIES: u8 = 4;
/// A blink that would start longer than this after its key was let go says nothing of it any more, and is dropped.
const LATE: Duration = Duration::from_secs(2);

/// What is known of a board that is followed, and what it is being asked.
struct Watch {
    /// The window that shows the keyboard. `None`: it is followed for the light for profiles alone.
    client: Option<Client>,
    map: Option<Map>,
    profile: Option<BoardProfile>,
    /// The number of the profile the board last said it is on. `None`: it has not said since it came.
    number: Option<u32>,
    asked: Option<Asked>,
    /// The next question is for the keys, not for the profile.
    stale: bool,
    /// The one more try for a part that failed is taken: no other one until the profile, the window or the board
    /// changes.
    retried: bool,
    /// The keys are asked for once more after the question under way, which may have read what is old by now.
    again: bool,
    /// What was read while such a key was let go: told once the board has said that it is still on that profile.
    held: Option<KeySetup>,
    /// When it is next asked. `None`: not before a key that switches its profile.
    next: Option<Instant>,
    /// Questions in a row without an answer. At two the map is dropped.
    failures: u8,
    /// What the window was last sent.
    sent: Option<(Labels, Option<BoardProfile>)>,
    change: Change,
}

/// The change of profile that a key makes, followed for the key of the new one to blink.
#[derive(Clone, Copy, Default)]
enum Change {
    /// None is followed.
    #[default]
    Idle,
    /// A key was let go at `since`: `answers` more may tell another profile than the board was on, where it leads.
    Sought { since: Instant, answers: u8 },
    /// It took the board to the profile `to`, whose map starts the blink. `missed`: that map did not come once, and
    /// the one more try is all it gets.
    Found {
        since: Instant,
        to: u32,
        missed: bool,
    },
}

impl Change {
    /// A read did not bring the map that is waited for.
    fn miss(&mut self) {
        if let Self::Found { missed, .. } = self
            && mem::replace(missed, true)
        {
            *self = Self::Idle;
        }
    }

    /// The board has no map to wait for.
    fn give_up_map(&mut self) {
        if matches!(self, Self::Found { .. }) {
            *self = Self::Idle;
        }
    }
}

struct Map {
    /// The layout the labels are for.
    layout: String,
    profile: u32,
    plain: Labels,
    /// While `Fn` is held.
    with_fn: Labels,
    /// The matrix place of the key that switches to this very profile, where the layout has one.
    own: Option<(u8, u8)>,
}

enum Question {
    Profile(Pending<u32>),
    Keys(Pending<KeySetup>),
}

struct Asked {
    question: Question,
    at: Instant,
    /// The layout of the board as it was asked.
    layout: String,
    /// A key that switches the profile was let go since it was sent: its answer says what the board was on, not where
    /// that key leads.
    old: bool,
}

impl Watch {
    fn new(now: Instant) -> Self {
        Self {
            client: None,
            map: None,
            profile: None,
            number: None,
            asked: None,
            stale: true,
            retried: false,
            again: false,
            held: None,
            next: Some(now),
            failures: 0,
            sent: None,
            change: Change::default(),
        }
    }

    /// The window of `client` shows the board now: all it shows is read anew. A change of profile on its way is
    /// followed on.
    fn attach(&mut self, client: Client, now: Instant) {
        (self.client, self.sent) = (Some(client), None);
        // A question under way is called off: it may not ask for all that a window shows.
        (self.map, self.profile, self.asked) = (None, None, None);
        (self.again, self.failures) = (false, 0);
        self.read_anew(now);
    }

    /// The keys are asked for with the next question, at once.
    fn read_anew(&mut self, now: Instant) {
        (self.stale, self.retried, self.held) = (true, false, None);
        self.next = Some(now);
    }

    /// What the board told may be old: it is dropped, and the keys are asked for again. What it is on then is no
    /// change.
    fn outdate(&mut self, now: Instant) {
        (self.map, self.profile, self.asked) = (None, None, None);
        (self.number, self.change) = (None, Change::default());
        self.read_anew(now);
    }

    /// No window shows it any more. The question under way and the poll were the window's, and are called off. The
    /// board is asked anew at once only for a blink: one is followed, or it has yet to say what it is on, without
    /// which the next key could not be seen to lead elsewhere.
    fn leave(&mut self, now: Instant) {
        (self.client, self.sent, self.again) = (None, None, false);
        (self.asked, self.held) = (None, None);
        let wanted = self.number.is_none() || !matches!(self.change, Change::Idle);
        self.next = wanted.then_some(now);
    }

    /// A key that switches the profile was let go: which one the board is on is asked at once, or once more after the
    /// question under way. `light`: the key of the profile it goes to is to blink.
    fn switched(&mut self, light: bool, now: Instant) {
        self.next = Some(now);
        if let Some(asked) = &mut self.asked {
            asked.old = true;
        }
        // A blink that waits was for an earlier key.
        self.change = if light {
            // The question for this key, and the ones after it.
            Change::Sought {
                since: now,
                answers: 1 + TRIES,
            }
        } else {
            Change::Idle
        };
    }

    /// The board said that it is on profile `number`, to a question that is `old` or not ([`Asked::old`]).
    fn told_number(&mut self, number: u32, old: bool) {
        // The first thing heard of a board is from a current answer: an old one may already tell where the key led.
        if old && self.number.is_none() {
            return;
        }
        if self.number.is_some_and(|was| was != number) {
            self.retried = false;
            self.change = match self.change {
                Change::Sought { since, .. } if !old => Change::Found {
                    since,
                    to: number,
                    missed: false,
                },
                sought @ Change::Sought { .. } => sought,
                // Nothing blinks for a profile it has left again, nor for one that no key took it to.
                Change::Found { .. } | Change::Idle => Change::Idle,
            };
        }
        self.number = Some(number);
    }

    /// The board answered a question that is `old` or not. It may have told the profile it is about to leave: it is
    /// asked again soon, unless a question is due now, which sees to that.
    fn answered(&mut self, old: bool, now: Instant) {
        let due = self.next.is_some_and(|at| at <= now);
        if let Change::Sought { answers, .. } = &mut self.change
            && !old
            && !due
        {
            *answers -= 1;
            if *answers == 0 {
                self.change = Change::Idle;
            } else {
                self.next = Some(now + AGAIN);
            }
        }
    }

    /// A question, `old` or not, got no answer or could not be sent at all.
    fn unanswered(&mut self, old: bool) {
        // A later key still has its answer to come.
        if !old {
            match self.change {
                Change::Sought { .. } => self.change = Change::Idle,
                _ => self.change.miss(),
            }
        }
        self.failures = self.failures.saturating_add(1);
        if self.failures >= 2 {
            // What is dropped is read again.
            if self.map.is_some() || self.profile.is_some() || self.held.is_some() {
                (self.stale, self.retried, self.held) = (true, false, None);
            }
            (self.map, self.profile) = (None, None);
        }
    }

    /// What failed is given its one more try: soon when a blink waits for it, as a late one says nothing, else with the
    /// poll, or here when there is none.
    fn try_again(&mut self, now: Instant) {
        if !self.stale || self.asked.is_some() {
            return;
        }
        if matches!(self.change, Change::Found { missed: true, .. }) {
            let soon = now + AGAIN;
            self.next = Some(self.next.map_or(soon, |due| due.min(soon)));
        } else if self.client.is_none() && self.failures < 2 {
            self.next.get_or_insert(now + EVERY);
        }
    }

    /// Takes what was read of the board, whose layout is `layout`.
    fn take(&mut self, setup: KeySetup, layout: &Layout) {
        // A read that is old is held back, never taken.
        self.told_number(setup.profile, false);
        self.stale = setup.missed && !self.retried;
        self.retried |= setup.missed;
        // Without the map its key cannot be told. The one more try may bring it, unless the board has none or that try
        // is taken.
        if setup.keys.is_none() {
            if self.stale {
                self.change.miss();
            } else {
                self.change.give_up_map();
            }
        }
        self.profile = setup.details;
        if let Some((keys, with_fn)) = setup.keys {
            // A key that needs no `Fn`, as the profile keys of the larger boards, goes before one that does.
            let own = own_key(layout, &keys, setup.profile)
                .or_else(|| own_key(layout, &with_fn, setup.profile));
            // Later cells win: with `Fn`, what is bound there, else what is without it.
            let with_fn = [keys.clone(), with_fn].concat();
            self.map = Some(Map {
                layout: layout.id.clone(),
                profile: setup.profile,
                plain: labels(layout, &keys),
                with_fn: labels(layout, &with_fn),
                own,
            });
            self.failures = 0;
        } else if setup.missed {
            // They did not come: the map of another profile goes at once, one of the same profile after a second
            // failure.
            self.failures = self.failures.saturating_add(1);
            let keep = self.failures < 2;
            self.map = self
                .map
                .take()
                .filter(|m| keep && m.profile == setup.profile);
        } else {
            // The board has none.
            (self.map, self.failures) = (None, 0);
        }
    }
}

/// The time the deadlines are held against, in tests: it stands still but for [`Legends::age`], so that none passes by
/// itself.
#[cfg(test)]
struct Clock(Instant);

#[cfg(test)]
impl Default for Clock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

#[derive(Default)]
pub struct Legends {
    /// One window at most among them.
    boards: HashMap<DeviceId, Watch>,
    #[cfg(test)]
    clock: Clock,
}

impl Legends {
    /// Whether a window shows the labels of a board.
    pub fn watching(&self) -> bool {
        self.shown().is_some()
    }

    /// The time questions and blinking keys go by.
    #[cfg(not(test))]
    pub fn now(&self) -> Instant {
        Instant::now()
    }

    #[cfg(test)]
    pub fn now(&self) -> Instant {
        self.clock.0
    }

    /// When the engine, which waits by the real time, has to wake for `due`.
    #[cfg(not(test))]
    pub fn wake_for(&self, due: Instant) -> Instant {
        due
    }

    #[cfg(test)]
    pub fn wake_for(&self, due: Instant) -> Instant {
        Instant::now() + due.saturating_duration_since(self.now())
    }

    /// The window of `client` is gone, or shows the preview no more. A question under way for it alone is called off.
    pub fn unwatch(&mut self, client: u64) {
        let now = self.now();
        let its = |w: &&mut Watch| w.client.as_ref().is_some_and(|c| c.id == client);
        let shown = self.boards.values_mut().filter(its);
        shown.for_each(|w| w.leave(now));
    }

    /// The board a window shows.
    pub fn shown(&self) -> Option<&DeviceId> {
        let mut boards = self.boards.iter();
        boards.find_map(|(id, w)| w.client.as_ref().map(|_| id))
    }

    /// The PC slept or the session was locked.
    pub fn outdate(&mut self) {
        let now = self.now();
        self.boards.values_mut().for_each(|w| w.outdate(now));
    }

    /// `board` was unplugged.
    pub fn forget(&mut self, board: &DeviceId) {
        let now = self.now();
        if let Some(watch) = self.boards.get_mut(board) {
            watch.outdate(now);
        }
    }

    /// Tests move the time on.
    #[cfg(test)]
    pub fn age(&mut self, by: Duration) {
        self.clock.0 += by;
    }
}

/// The matrix place of the key of `map` that switches to the profile `number`, where `layout` has a key there. A profile
/// linked to a program has a number no key is for.
fn own_key(layout: &Layout, map: &KeyMap, number: u32) -> Option<(u8, u8)> {
    let its = map
        .iter()
        .filter(|(_, what)| matches!(what, KeyUse::Profile(n) if u32::from(*n) == number));
    its.map(|&(at, _)| at)
        .find(|at| layout.switches().any(|switch| switch == *at))
}

/// The labels of `layout` that differ from what its caps say.
fn labels(layout: &Layout, map: &KeyMap) -> Labels {
    let map: HashMap<_, _> = map.iter().map(|(cell, what)| (*cell, what)).collect();
    // By switch: the lights of a space bar share one.
    let keys = layout.switches().zip(&layout.keys);
    keys.filter_map(|(cell, key)| {
        let label = match map.get(&cell)? {
            KeyUse::Key(usage) => match key_from_usage(*usage) {
                Some(id) if id == key.id.base() => return None,
                Some(id) => {
                    let on_board = layout.key(id).map(|k| k.label.clone());
                    let on_cap = on_board.filter(|label| !label.is_empty());
                    let text = on_cap.unwrap_or_else(|| name(id));
                    match apart(id) {
                        Some(which) if text == key.label => format!("{which} {text}"),
                        _ => text,
                    }
                }
                // A key of HID that no keyboard here has, such as `F13`.
                None => "?".to_owned(),
            },
            KeyUse::Profile(number) => format!("P{}", u32::from(*number) + 1),
            KeyUse::Named(name) => (*name).to_owned(),
        };
        (label != key.label).then_some((key.id, label))
    })
    .collect()
}

/// What goes before the label of `id` on a cap that reads the same, as another key has the same words there.
fn apart(id: KeyId) -> Option<&'static str> {
    use KeyId::*;
    Some(match id {
        ShiftLeft | ControlLeft | AltLeft | MetaLeft => "L",
        ShiftRight | ControlRight | AltRight | MetaRight => "R",
        Numpad0 | Numpad1 | Numpad2 | Numpad3 | Numpad4 | Numpad5 | Numpad6 | Numpad7 | Numpad8
        | Numpad9 | NumpadDecimal | NumpadDivide | NumpadMultiply | NumpadSubtract | NumpadAdd => {
            "Num"
        }
        Digit0 | Digit1 | Digit2 | Digit3 | Digit4 | Digit5 | Digit6 | Digit7 | Digit8 | Digit9
        | Minus | Period | Slash => "Main",
        IntlBackslash => "ISO",
        _ => return None,
    })
}

/// The label of a key the board has no cap for, as the layouts of larger boards have it.
fn name(id: KeyId) -> String {
    let short = match id {
        KeyId::PrintScreen => "Prt",
        KeyId::ScrollLock => "Scr",
        KeyId::Pause => "Pau",
        KeyId::Backquote => "`",
        KeyId::Insert => "Ins",
        KeyId::Delete => "Del",
        KeyId::PageUp => "PgUp",
        KeyId::PageDown => "PgDn",
        KeyId::IntlBackslash => "\\",
        KeyId::ArrowUp => "\u{2191}",
        KeyId::ArrowLeft => "\u{2190}",
        KeyId::ArrowDown => "\u{2193}",
        KeyId::ArrowRight => "\u{2192}",
        KeyId::ContextMenu => "Menu",
        KeyId::NumLock => "Num",
        KeyId::NumpadDivide => "/",
        KeyId::NumpadMultiply => "*",
        KeyId::NumpadSubtract => "-",
        KeyId::NumpadAdd => "+",
        KeyId::NumpadEnter => "Ent",
        KeyId::NumpadDecimal => ".",
        KeyId::ShiftLeft | KeyId::ShiftRight => "Shift",
        KeyId::ControlLeft | KeyId::ControlRight => "Ctrl",
        KeyId::AltLeft | KeyId::AltRight => "Alt",
        KeyId::MetaLeft | KeyId::MetaRight => "Win",
        // `F5`, `Home`, `Numpad4`.
        _ => {
            let text = id.to_string();
            return text.trim_start_matches("Numpad").to_owned();
        }
    };
    short.to_owned()
}

impl Engine {
    /// The board `id`, while it is there.
    fn live_of(&self, id: &DeviceId) -> Option<&Live> {
        let device = self.devices.iter().find(|d| &d.id == id && d.connected())?;
        device.live.as_ref()
    }

    /// The window of `client`, which shows the preview, shows the picture of `device` now, or has become the active
    /// window again: its keys are asked for anew, as the user may come from the vendor's app.
    pub(super) fn show_labels(&mut self, client: &Client, device: DeviceId) -> Response {
        if !self.preview.has(client.id) {
            return Response::Error("subscribe to the preview first".into());
        }
        if self.find(&device).is_none() {
            return Response::Error("no such keyboard".into());
        }
        let now = self.legends.now();
        match self.legends.boards.get_mut(&device) {
            Some(watch) if watch.client.as_ref().is_some_and(|c| c.id == client.id) => {
                // Keys that are on their way may have been read before the user's last change. One question at a time.
                if matches!(&watch.asked, Some(a) if matches!(a.question, Question::Keys(_))) {
                    watch.again = true;
                } else {
                    watch.asked = None;
                    watch.read_anew(now);
                }
                watch.sent = None;
            }
            _ => {
                // A window shows one board.
                let shown = self.legends.boards.values_mut();
                let shown = shown.filter(|w| w.client.is_some());
                shown.for_each(|w| w.leave(now));
                // A board that is followed already stays so.
                let boards = &mut self.legends.boards;
                let watch = boards.entry(device).or_insert_with(|| Watch::new(now));
                watch.attach(client.clone(), now);
            }
        }
        Response::Ok
    }

    /// Whether the board `id` may be asked now: it is there, alone of its model, in no layout check or calibration, and
    /// the session is neither locked nor the display off.
    fn askable(&self, id: &DeviceId) -> bool {
        !self.pause.locked
            && !self.pause.display_off
            && self.live_of(id).is_some_and(|live| {
                live.check.is_none()
                    && live.calibration.is_none()
                    && self.slots[live.slot].brand.factory.fn_interface().is_some()
            })
            && self.alone(id).is_some()
    }

    /// Whether the board a window shows may be asked now.
    pub(super) fn labels_askable(&self) -> bool {
        self.legends.shown().is_some_and(|id| self.askable(id))
    }

    /// When a board is to be asked, or its question is overdue. `None` while nothing is to be asked.
    pub(super) fn next_legends(&self) -> Option<Instant> {
        let boards = self.legends.boards.iter();
        let due = boards
            .filter(|(id, _)| self.askable(id))
            .filter_map(|(_, w)| w.asked.as_ref().map(|a| a.at + EXPIRY).or(w.next))
            .min();
        due.map(|due| self.legends.wake_for(due))
    }

    /// Whether the key of a new profile is to blink: the setting is on and the light is not switched off.
    pub(super) fn blinks_profiles(&self) -> bool {
        self.light && self.profiles.settings().profile_light
    }

    /// Whether a key of `id` could blink now: it can be asked, and tells that a profile key is let go.
    pub(super) fn can_blink(&self, id: &DeviceId) -> bool {
        self.askable(id)
            && self.live_of(id).is_some_and(|live| {
                self.slots[live.slot]
                    .brand
                    .factory
                    .key_interface()
                    .is_some()
            })
    }

    /// The board with the USB ids `board` that a window shows or the light for profiles follows, if it can be told
    /// from the others and asked now.
    pub(super) fn followed(&self, board: (u16, u16)) -> Option<DeviceId> {
        let mut boards = self.legends.boards.keys();
        let its = |id: &&DeviceId| self.alone(id) == Some(board) && self.askable(id);
        boards.find(its).cloned()
    }

    /// A key that switches the profile was let go on the followed board `id`.
    pub(super) fn profile_switched(&mut self, id: &DeviceId) {
        let light = self.blinks_profiles();
        let now = self.legends.now();
        if let Some(watch) = self.legends.boards.get_mut(id) {
            watch.switched(light, now);
        }
        self.update_legends();
    }

    /// The boards to follow: the one a window shows, and while a new profile is to blink every one that tells of its
    /// keys and can be asked.
    fn follow_boards(&mut self, now: Instant) {
        let on = self.blinks_profiles();
        let tells = |d: &&Device| {
            d.live.as_ref().is_some_and(|live| {
                let factory = self.slots[live.slot].brand.factory;
                factory.fn_interface().is_some() && factory.key_interface().is_some()
            })
        };
        let lit: Vec<&DeviceId> = self
            .devices
            .iter()
            .filter(|d| on && tells(d))
            .map(|d| &d.id)
            .collect();
        self.legends
            .boards
            .retain(|id, watch| watch.client.is_some() || lit.contains(&id));
        for id in lit {
            if !self.legends.boards.contains_key(id) {
                self.legends.boards.insert(id.clone(), Watch::new(now));
            }
        }
        if !on {
            let shown = self.legends.boards.values_mut();
            shown.for_each(|w| w.change = Change::Idle);
        }
    }

    /// Takes the answers of the followed boards, asks them what is due, has the key of a new profile blink, and tells
    /// the window what changed.
    pub(super) fn update_legends(&mut self) {
        let now = self.legends.now();
        self.follow_boards(now);
        let ids: Vec<DeviceId> = self.legends.boards.keys().cloned().collect();
        let mut relit = false;
        for id in ids {
            relit |= self.update_board(&id, now);
        }
        self.publish_labels();
        if relit {
            self.show_signs();
        }
    }

    /// [`Self::update_legends`] for one board; whether a blinking key started or stopped.
    fn update_board(&mut self, device: &DeviceId, now: Instant) -> bool {
        // What was read of a board that is gone, has another layout or cannot be told from another says nothing.
        let layout = self.live_of(device).map(|live| live.layout.id.clone());
        let lost = layout.is_none() || self.alone(device).is_none();
        let askable = self.askable(device);
        let Some(watch) = self.legends.boards.get_mut(device) else {
            return false;
        };
        let was = watch.number;
        let other = |of: &String| Some(of) != layout.as_ref();
        if lost
            || watch.map.as_ref().is_some_and(|m| other(&m.layout))
            || watch.asked.as_ref().is_some_and(|a| other(&a.layout))
        {
            watch.outdate(now);
        }
        if !askable {
            // Dropping the question calls it off. With no poll to do it, the board is asked once it can be again, as a
            // key let go meanwhile is not heard.
            if watch.asked.take().is_some() || watch.client.is_none() {
                watch.next = Some(now);
            }
            watch.change = Change::Idle;
            return self.signs.stop_blink(device);
        }
        if let Some(asked) = watch.asked.take() {
            let waits = now < asked.at + EXPIRY;
            let live = self.devices.iter().find(|d| &d.id == device);
            let layout = live.and_then(|d| d.live.as_ref()).map(|live| &live.layout);
            // `None`: it is on its way still.
            let answered = match &asked.question {
                Question::Profile(answer) => match answer.try_recv() {
                    Ok(profile) => {
                        watch.failures = 0;
                        match watch.held.take() {
                            // A key was let go since this was asked: the next answer counts.
                            Some(setup) if asked.old => {
                                watch.told_number(profile, true);
                                watch.held = Some(setup);
                            }
                            Some(setup) if setup.profile == profile => {
                                if let Some(layout) = layout {
                                    watch.take(setup, layout);
                                }
                            }
                            // What is on show, or was read, is of another profile: one failure drops it.
                            held if held.is_some() || Some(profile) != watch.number => {
                                watch.read_anew(now);
                                watch.told_number(profile, asked.old);
                                watch.failures = 1;
                            }
                            _ => {}
                        }
                        Some(true)
                    }
                    Err(TryRecvError::Empty) if waits => None,
                    Err(_) => Some(false),
                },
                Question::Keys(answer) => match answer.try_recv() {
                    Ok(setup) if asked.old => {
                        watch.told_number(setup.profile, true);
                        watch.held = Some(setup);
                        Some(true)
                    }
                    Ok(setup) => {
                        if let Some(layout) = layout {
                            watch.take(setup, layout);
                        }
                        Some(true)
                    }
                    Err(TryRecvError::Empty) if waits => None,
                    Err(_) => Some(false),
                },
            };
            match answered {
                None => watch.asked = Some(asked),
                Some(true) => watch.answered(asked.old, now),
                Some(false) => watch.unanswered(asked.old),
            }
            watch.try_again(now);
        }
        // The board has left the profile whose key may still blink.
        let mut relit = was.is_some() && was != watch.number && self.signs.stop_blink(device);
        if let Change::Found { since, to, .. } = watch.change
            && let Some(map) = watch.map.as_ref().filter(|m| m.profile == to)
        {
            if let Some(at) = map.own.filter(|_| now.duration_since(since) <= LATE) {
                self.signs.blink(device, at, now);
                relit = true;
            }
            watch.change = Change::Idle;
        }
        if watch.asked.is_none() && mem::take(&mut watch.again) {
            watch.read_anew(now);
        }
        if watch.asked.is_none() && watch.next.is_some_and(|due| due <= now) {
            let shown = watch.client.is_some();
            watch.next = shown.then(|| now + EVERY);
            // What is held is told or dropped before anything else is read.
            let keys = watch.stale && watch.held.is_none();
            let dev = self.devices.iter().find(|d| &d.id == device);
            let found = dev.and_then(|d| {
                let live = d.live.as_ref()?;
                let interface = self.slots[live.slot].brand.factory.fn_interface()?;
                Some((d.usb, interface, live.layout.id.clone()))
            });
            if let Some((usb, interface, layout)) = found {
                // `usb` names the model: which id the board has on USB now is for the one who asks to find.
                let answered = self.fn_queries.waker();
                // The name and settings of the profile are for a window alone.
                let question = if !keys {
                    let profile = self.host.read_profile(usb, interface, answered);
                    profile.map(Question::Profile)
                } else if shown {
                    let setup = self.host.read_keys(usb, interface, answered);
                    setup.map(Question::Keys)
                } else {
                    let maps = self.host.read_maps(usb, interface, answered);
                    maps.map(Question::Keys)
                };
                match question {
                    Some(question) => {
                        watch.asked = Some(Asked {
                            question,
                            at: now,
                            layout,
                            old: false,
                        });
                    }
                    None => {
                        watch.unanswered(false);
                        watch.try_again(now);
                    }
                }
            }
        }
        relit
    }

    /// Sends the window the labels of the board it shows, when they are not those it has: those of its `Fn` layer
    /// while `Fn` is held on it.
    pub(super) fn publish_labels(&mut self) {
        let Some(device) = self.legends.shown().cloned() else {
            return;
        };
        let board = self.alone(&device);
        let fn_held = board.is_some_and(|usb| self.signs.fn_down_on(usb));
        let Some(watch) = self.legends.boards.get_mut(&device) else {
            return;
        };
        let Some(client) = &watch.client else {
            return;
        };
        let labels = watch.map.as_ref().map_or_else(Labels::new, |map| {
            if fn_held {
                map.with_fn.clone()
            } else {
                map.plain.clone()
            }
        });
        let now = (labels, watch.profile.clone());
        if watch.sent.as_ref() != Some(&now) {
            watch.sent = Some(now.clone());
            let (labels, profile) = now;
            client.outbox.push_event(Event::Labels {
                device,
                labels,
                profile,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_differs_from_the_caps_is_named() {
        use KeyId::*;
        let layout = crate::engine::fake::layout(
            "row",
            led_core::LayoutVariant::Ansi,
            &[KeyW, KeyA, Space, MetaRight, Fn, ControlRight, SpaceLeft],
        );
        let cell = |i: usize| layout.keys[i].matrix;
        let map = vec![
            (cell(0), KeyUse::Key(0x52)), // the up arrow
            (cell(1), KeyUse::Key(0x04)), // A, as its cap says
            (cell(2), KeyUse::Key(0x2C)), // the space bar types a space
            (cell(3), KeyUse::Key(0x65)),
            (cell(4), KeyUse::Key(0x68)), // F13
            (cell(5), KeyUse::Named("Fn")),
            (cell(6), KeyUse::Key(0x28)),
            ((5, 20), KeyUse::Named("Mute")),
        ];
        let expected = [
            (KeyW, "\u{2191}"),
            (MetaRight, "Menu"),
            (Fn, "?"),
            (ControlRight, "Fn"),
            (SpaceLeft, "Enter"),
        ];
        let expected = expected.map(|(key, label)| (key, label.to_owned()));
        assert_eq!(labels(&layout, &map), Labels::from(expected));
        assert!(labels(&layout, &KeyMap::new()).is_empty());
        assert_eq!(name(F5), "F5");
        assert_eq!(name(Numpad4), "4");
    }

    #[test]
    fn a_key_set_to_another_with_the_same_words_is_told_apart() {
        use KeyId::*;
        let keys = [ShiftLeft, ShiftRight, Digit1];
        let mut layout = crate::engine::fake::layout("row", led_core::LayoutVariant::Ansi, &keys);
        for (key, label) in layout.keys.iter_mut().zip(["Shift", "Shift", "1"]) {
            key.label = label.into();
        }
        let cell = |i: usize| layout.keys[i].matrix;
        let map = vec![
            (cell(0), KeyUse::Key(0xE5)), // the right Shift
            (cell(1), KeyUse::Key(0xE5)), // as it is
            (cell(2), KeyUse::Key(0x59)), // the 1 of a numpad this board lacks
        ];
        let expected = [(ShiftLeft, "R Shift"), (Digit1, "Num 1")];
        let expected = expected.map(|(key, label)| (key, label.to_owned()));
        assert_eq!(labels(&layout, &map), Labels::from(expected));
    }
}
