//! What stands on the keys where the user has set them to something else than their caps say, and the profile the
//! board is on, for the keyboard whose picture the window shows. Its board is asked for both when the window asks for
//! the labels, then every [`EVERY`] only which profile it is on (also as a key that switches it is let go), and for
//! both again when that is another one. Nothing is asked while no window shows the keyboard, and what a board told is
//! kept in memory only, for that window.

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

use super::{Engine, devices::Live, fn_queries::EXPIRY};
use crate::client::Client;

pub type Labels = BTreeMap<KeyId, String>;

/// How often a shown board is asked which profile it is on.
pub const EVERY: Duration = Duration::from_secs(10);

/// The window that shows a keyboard, and what its board told.
struct Watch {
    client: Client,
    device: DeviceId,
    map: Option<Map>,
    profile: Option<BoardProfile>,
    asked: Option<Asked>,
    /// The next question is for the keys, not for the profile.
    stale: bool,
    /// The keys are asked for once more after the question under way, which may have read what is old by now.
    again: bool,
    next: Instant,
    /// Questions in a row without an answer. At two the map is dropped.
    failures: u8,
    /// What the window was last sent.
    sent: Option<(Labels, Option<BoardProfile>)>,
}

struct Map {
    /// The layout the labels are for.
    layout: String,
    profile: u32,
    plain: Labels,
    /// While `Fn` is held.
    with_fn: Labels,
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
}

impl Watch {
    /// What the board told may be old: it is dropped, and the keys are asked for again.
    fn outdate(&mut self, now: Instant) {
        (self.map, self.profile, self.asked) = (None, None, None);
        self.stale = true;
        self.next = now;
    }

    fn failed(&mut self) {
        self.failures = self.failures.saturating_add(1);
        if self.failures >= 2 {
            (self.map, self.profile) = (None, None);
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
    watch: Option<Watch>,
    #[cfg(test)]
    clock: Clock,
}

impl Legends {
    /// Whether a window shows the labels of a board.
    pub fn watching(&self) -> bool {
        self.watch.is_some()
    }

    #[cfg(not(test))]
    fn now(&self) -> Instant {
        Instant::now()
    }

    #[cfg(test)]
    fn now(&self) -> Instant {
        self.clock.0
    }

    /// When the engine, which waits by the real time, has to wake for `due`.
    #[cfg(not(test))]
    fn wake_for(&self, due: Instant) -> Instant {
        due
    }

    #[cfg(test)]
    fn wake_for(&self, due: Instant) -> Instant {
        Instant::now() + due.saturating_duration_since(self.now())
    }

    /// The window of `client` is gone, or shows the preview no more. A question under way is called off.
    pub fn unwatch(&mut self, client: u64) {
        if self.watch.as_ref().is_some_and(|w| w.client.id == client) {
            self.watch = None;
        }
    }

    /// A key that switches the profile was let go on the watched board: which one it is on is asked at once, or once
    /// more after the question under way.
    pub fn switched(&mut self) {
        let now = self.now();
        if let Some(watch) = &mut self.watch {
            watch.next = now;
        }
    }

    /// The board a window shows.
    pub fn shown(&self) -> Option<&DeviceId> {
        self.watch.as_ref().map(|w| &w.device)
    }

    /// The PC slept or the session was locked.
    pub fn outdate(&mut self) {
        let now = self.now();
        if let Some(watch) = &mut self.watch {
            watch.outdate(now);
        }
    }

    /// `board` was unplugged.
    pub fn forget(&mut self, board: &DeviceId) {
        if self.watch.as_ref().is_some_and(|w| &w.device == board) {
            self.outdate();
        }
    }

    /// Tests move the time on.
    #[cfg(test)]
    pub fn age(&mut self, by: Duration) {
        self.clock.0 += by;
    }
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
        match &mut self.legends.watch {
            Some(watch) if watch.client.id == client.id && watch.device == device => {
                // Keys that are on their way may have been read before the user's last change. One question at a time.
                if matches!(&watch.asked, Some(a) if matches!(a.question, Question::Keys(_))) {
                    watch.again = true;
                } else {
                    (watch.asked, watch.stale, watch.next) = (None, true, now);
                }
                watch.sent = None;
            }
            watch => {
                *watch = Some(Watch {
                    client: client.clone(),
                    device,
                    map: None,
                    profile: None,
                    asked: None,
                    stale: true,
                    again: false,
                    next: now,
                    failures: 0,
                    sent: None,
                });
            }
        }
        Response::Ok
    }

    /// Whether the watched board may be asked now: it is there, alone of its model, in no layout check or calibration,
    /// and the session is neither locked nor the display off.
    pub(super) fn labels_askable(&self) -> bool {
        let Some(watch) = &self.legends.watch else {
            return false;
        };
        let live = self.live_of(&watch.device);
        !self.pause.locked
            && !self.pause.display_off
            && live.is_some_and(|live| {
                live.check.is_none()
                    && live.calibration.is_none()
                    && self.slots[live.slot].factory.fn_interface().is_some()
            })
            && self.alone(&watch.device).is_some()
    }

    /// When the board is to be asked, or its question is overdue. `None` while nothing is to be asked.
    pub(super) fn next_legends(&self) -> Option<Instant> {
        let watch = self.legends.watch.as_ref();
        let watch = watch.filter(|_| self.labels_askable())?;
        let due = watch.asked.as_ref().map_or(watch.next, |a| a.at + EXPIRY);
        Some(self.legends.wake_for(due))
    }

    /// Takes the answer of the watched board, asks it what is due, and tells the window what changed.
    pub(super) fn update_legends(&mut self) {
        let Some(watch) = &self.legends.watch else {
            return;
        };
        let device = watch.device.clone();
        // What was read of a board that is gone, has another layout or cannot be told from another says nothing.
        let layout = self.live_of(&device).map(|live| live.layout.id.clone());
        let lost = layout.is_none() || self.alone(&device).is_none();
        let askable = self.labels_askable();
        let now = self.legends.now();
        let Some(watch) = &mut self.legends.watch else {
            return;
        };
        let other = |of: &String| Some(of) != layout.as_ref();
        if lost
            || watch.map.as_ref().is_some_and(|m| other(&m.layout))
            || watch.asked.as_ref().is_some_and(|a| other(&a.layout))
        {
            watch.outdate(now);
        }
        if !askable {
            // Dropping the question calls it off.
            watch.asked = None;
            self.publish_labels();
            return;
        }
        if let Some(asked) = watch.asked.take() {
            let waits = now < asked.at + EXPIRY;
            match &asked.question {
                Question::Profile(answer) => match answer.try_recv() {
                    Ok(profile) => {
                        watch.failures = 0;
                        let other_map = watch.map.as_ref().is_some_and(|m| m.profile != profile);
                        if other_map || watch.profile.as_ref().is_some_and(|p| p.id != profile) {
                            // What is on show is of another profile: one failure drops it.
                            (watch.stale, watch.failures, watch.next) = (true, 1, now);
                        }
                    }
                    Err(TryRecvError::Empty) if waits => watch.asked = Some(asked),
                    Err(_) => watch.failed(),
                },
                Question::Keys(answer) => match answer.try_recv() {
                    Ok(setup) => {
                        let live = self.devices.iter().find(|d| d.id == device);
                        if let Some(live) = live.and_then(|d| d.live.as_ref()) {
                            watch.profile = setup.details;
                            if let Some((keys, with_fn)) = setup.keys {
                                // Later cells win: with `Fn`, what is bound there, else what is without it.
                                let with_fn = [keys.clone(), with_fn].concat();
                                watch.map = Some(Map {
                                    layout: asked.layout.clone(),
                                    profile: setup.profile,
                                    plain: labels(&live.layout, &keys),
                                    with_fn: labels(&live.layout, &with_fn),
                                });
                                (watch.stale, watch.failures) = (false, 0);
                            } else {
                                // The details came, the keys did not: the map of another profile goes at once, one of
                                // the same profile after a second failure.
                                watch.failures = watch.failures.saturating_add(1);
                                let profile = setup.profile;
                                let keep = watch.failures < 2;
                                watch.map =
                                    watch.map.take().filter(|m| keep && m.profile == profile);
                            }
                        }
                    }
                    Err(TryRecvError::Empty) if waits => watch.asked = Some(asked),
                    Err(_) => watch.failed(),
                },
            }
        }
        if watch.asked.is_none() && mem::take(&mut watch.again) {
            (watch.stale, watch.next) = (true, now);
        }
        if watch.asked.is_none() && watch.next <= now {
            watch.next = now + EVERY;
            let stale = watch.stale || watch.map.is_none();
            let dev = self.devices.iter().find(|d| d.id == device);
            let found = dev.and_then(|d| {
                let live = d.live.as_ref()?;
                let interface = self.slots[live.slot].factory.fn_interface()?;
                Some((d.usb, interface, live.layout.id.clone()))
            });
            if let Some((usb, interface, layout)) = found {
                // `usb` names the model: which id the board has on USB now is for the one who asks to find.
                let answered = self.fn_queries.waker();
                let question = if stale {
                    let keys = self.host.read_keys(usb, interface, answered);
                    keys.map(Question::Keys)
                } else {
                    let profile = self.host.read_profile(usb, interface, answered);
                    profile.map(Question::Profile)
                };
                match question {
                    Some(question) => {
                        watch.asked = Some(Asked {
                            question,
                            at: now,
                            layout,
                        });
                    }
                    None => watch.failed(),
                }
            }
        }
        self.publish_labels();
    }

    /// Sends the window the labels of the board it shows, when they are not those it has: those of its `Fn` layer
    /// while `Fn` is held on it.
    pub(super) fn publish_labels(&mut self) {
        let Some(watch) = &self.legends.watch else {
            return;
        };
        let board = self.alone(&watch.device);
        let fn_held = board.is_some_and(|usb| self.signs.fn_down_on(usb));
        let Some(watch) = &mut self.legends.watch else {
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
            watch.client.outbox.push_event(Event::Labels {
                device: watch.device.clone(),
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
