//! The profile a board is on, what stands on the keys where the user has set them to something else than their caps say,
//! and which key was pressed when Windows hears one. A board that can be asked is asked when its profile changes, and
//! every now and then, because the vendor's app may change its keys and a program may change its profile: while someone
//! looks at the keyboard in the window, and seldom while an effect or the sleep mode goes by the key that was pressed.

use std::{
    collections::{BTreeMap, HashMap},
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use led_core::{
    BoardProfile, DeviceId, KeyId, KeyMap, KeySetup, KeyUse, Layout, settings::SleepEffect,
};
use platform::vendor_keys::key_from_usage;

use super::Engine;

pub type Labels = BTreeMap<KeyId, String>;

const EVERY: Duration = Duration::from_secs(2);
/// The same while nobody looks.
const SELDOM: Duration = Duration::from_secs(30);
/// After no answer: a board that cannot tell will not soon.
const AFTER_NONE: Duration = Duration::from_secs(30);
/// A board may tell the profile it is about to leave: after the key of a profile it is asked again this often, and
/// this many times, unless it tells another one.
const AGAIN: Duration = Duration::from_millis(150);
const TRIES: u8 = 4;
/// How often a board that was asked is looked at for the answer.
const LOOK: Duration = Duration::from_millis(8);

/// What the boards were asked and told.
#[derive(Default)]
pub struct Legends {
    /// The questions. A board that is not here was not asked yet.
    asked: HashMap<DeviceId, Asked>,
    /// The profile each board told last, whether someone looks or not.
    known: HashMap<DeviceId, BoardProfile>,
    /// A key for a profile was pressed: it blinks when the board tells another profile than before.
    /// The number: how many more times it is asked.
    taken: HashMap<DeviceId, (KeyId, u8)>,
    /// See [`typing`]: without `Fn`, and with it.
    typing: HashMap<DeviceId, [HashMap<KeyId, KeyId>; 2]>,
    /// The key of each board that was pressed when Windows last heard a key go down. Its release is of that one, also
    /// when `Fn` or the profile is another by then.
    pressed: HashMap<DeviceId, HashMap<KeyId, KeyId>>,
}

struct Asked {
    /// The answer on its way.
    coming: Option<Receiver<KeySetup>>,
    /// When to look for it, or to ask again.
    next: Instant,
}

impl Legends {
    /// The profile of the boards changed: what they told, or are about to, is old.
    pub fn outdate(&mut self) {
        self.asked.clear();
    }

    /// Windows heard `key` go down.
    pub fn key_down(&mut self, key: KeyId, with_fn: bool) {
        for (board, typing) in &self.typing {
            let there = typing[usize::from(with_fn)].get(&key).copied();
            let pressed = self.pressed.entry(board.clone()).or_default();
            pressed.insert(key, there.unwrap_or(key));
        }
    }

    /// The key of the board that was pressed when Windows heard `key`: another one where the user has set it so.
    pub fn pressed_at(&self, board: &DeviceId, key: KeyId) -> KeyId {
        let there = self.pressed.get(board).and_then(|p| p.get(&key));
        there.copied().unwrap_or(key)
    }

    pub fn profile_key(&mut self, board: DeviceId, key: KeyId) {
        self.taken.insert(board, (key, TRIES));
    }
}

/// The key of `layout` that types each key, where the user has set one to another. One that types what its cap says
/// goes before the others.
fn typing(layout: &Layout, map: &KeyMap) -> HashMap<KeyId, KeyId> {
    let mut out = HashMap::new();
    // Later cells win over earlier ones.
    let map: BTreeMap<_, _> = map.iter().map(|(cell, what)| (*cell, what)).collect();
    for (cell, what) in map {
        let key = layout.keys.iter().find(|k| k.matrix == cell);
        if let (Some(key), KeyUse::Key(usage)) = (key, what)
            && let Some(id) = key_from_usage(*usage)
        {
            // The lights of a space bar are one key.
            if id == key.id.base() {
                out.insert(id, id);
            } else {
                out.entry(id).or_insert(key.id);
            }
        }
    }
    out
}

/// The labels of `layout` that differ from what its caps say.
pub fn labels(layout: &Layout, map: &KeyMap) -> Labels {
    let map: HashMap<_, _> = map.iter().map(|(cell, what)| (*cell, what)).collect();
    let label = |key: &led_core::KeyDef| {
        let label = match map.get(&key.matrix)? {
            KeyUse::Key(usage) => {
                let id = key_from_usage(*usage)?;
                if id == key.id {
                    return None;
                }
                let on_board = layout.keys.iter().find(|k| k.id == id);
                on_board.map_or_else(|| name(id), |k| k.label.clone())
            }
            KeyUse::Named(name) => name.clone(),
        };
        (!label.is_empty() && label != key.label).then_some((key.id, label))
    };
    // The space bar has no label, and its lights are no keys.
    let keys = layout.keys.iter().filter(|k| k.id.base() != KeyId::Space);
    keys.filter_map(label).collect()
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
    /// Whether someone looks, or a setting goes by the profile of a board.
    fn asks_boards(&self) -> bool {
        let settings = self.profiles.settings();
        let wakes_by_key = settings.sleep && settings.sleep_effect == SleepEffect::Key;
        // An effect that reads keys lights the one that was pressed, not the one it types.
        let reads_keys = self.scenes.values().any(|scene| scene.listens);
        let goes_by_it = settings.profile_light || wakes_by_key || reads_keys;
        !self.preview.is_empty() || goes_by_it && !self.paused()
    }

    /// When a board is to be asked or looked at. `None` while nothing needs to know.
    pub(super) fn next_legends(&self) -> Option<Instant> {
        if !self.asks_boards() {
            return None;
        }
        let boards = self.devices.iter().filter(|d| d.connected());
        let tells = boards.filter(|d| {
            let live = d.live.as_ref();
            live.is_some_and(|l| self.slots[l.slot].factory.fn_interface().is_some())
        });
        tells
            .map(|d| self.legends.asked.get(&d.id).map_or(self.epoch, |a| a.next))
            .min()
    }

    /// Someone starts to look, or the last one stopped. Unless a setting keeps asking, the profile may change with
    /// nobody to see it, which is no news later, and the one told before may be wrong by then.
    pub(super) fn legends_watched(&mut self) {
        if self.preview.is_empty() {
            self.legends.outdate();
            if !self.asks_boards() {
                self.devices.iter_mut().for_each(|d| d.profile = None);
            }
        }
    }

    /// Asks the boards whose time has come, and takes their answers.
    pub(super) fn update_legends(&mut self) {
        if !self.asks_boards() {
            return;
        }
        let watched = !self.preview.is_empty();
        let now = Instant::now();
        for i in 0..self.devices.len() {
            let dev = &self.devices[i];
            let Some(live) = dev.live.as_ref().filter(|_| dev.connected()) else {
                self.legends.known.remove(&dev.id);
                self.legends.taken.remove(&dev.id);
                self.devices[i].profile = None;
                continue;
            };
            let factory = self.slots[live.slot].factory;
            let Some(interface) = factory.fn_interface() else {
                continue;
            };
            let asked = self.legends.asked.get(&dev.id);
            if asked.is_some_and(|a| a.next > now) {
                continue;
            }
            let (coming, wait) = match asked.and_then(|a| a.coming.as_ref()) {
                Some(answer) => match answer.try_recv() {
                    Ok(setup) => {
                        let KeySetup {
                            profile,
                            keys,
                            with_fn,
                        } = setup;
                        let plain = typing(&live.layout, &keys);
                        // Later cells win over earlier ones.
                        let with_fn = [keys.clone(), with_fn].concat();
                        let typing = [plain, typing(&live.layout, &with_fn)];
                        if watched {
                            let plain = labels(&live.layout, &keys);
                            let with_fn = labels(&live.layout, &with_fn);
                            let dev = &mut self.devices[i];
                            dev.legends = plain;
                            dev.fn_legends = with_fn;
                        }
                        // The bar of the window names it on every screen.
                        self.devices[i].profile = Some(profile.clone());
                        let board = self.devices[i].id.clone();
                        self.legends.typing.insert(board.clone(), typing);
                        let wait = if self.board_told(board, Some(profile), now) {
                            AGAIN
                        } else if watched {
                            EVERY
                        } else {
                            SELDOM
                        };
                        (None, wait)
                    }
                    Err(TryRecvError::Empty) => {
                        if let Some(asked) = self.legends.asked.get_mut(&dev.id) {
                            asked.next = now + LOOK;
                        }
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.board_told(self.devices[i].id.clone(), None, now);
                        (None, AFTER_NONE)
                    }
                },
                None => {
                    // `dev.usb` is the id of the model, see `read_fn_layers`.
                    let base = |u: &&platform::system_events::UsbId| {
                        factory.base_usb(u.vid, u.pid) == dev.usb
                    };
                    let usb = self.usb.iter().find(base);
                    let answer = usb.and_then(|u| self.host.read_keys((u.vid, u.pid), interface));
                    let wait = if answer.is_some() { LOOK } else { AFTER_NONE };
                    (answer, wait)
                }
            };
            let next = now + wait;
            let id = self.devices[i].id.clone();
            self.legends.asked.insert(id, Asked { coming, next });
        }
    }

    /// `board` told its profile, or could not (`None`). The key that took it blinks if it is another one, and also
    /// when that is not known. Whether it is to be asked again soon: the key was pressed and it is the same one still.
    fn board_told(&mut self, board: DeviceId, profile: Option<BoardProfile>, now: Instant) -> bool {
        let taken = self.legends.taken.remove(&board);
        let before = self.legends.known.get(&board);
        let same = matches!((before, &profile), (Some(b), Some(p)) if b.id == p.id);
        let again = taken.filter(|&(_, left)| same && left > 0);
        if let Some((key, left)) = again {
            self.legends.taken.insert(board.clone(), (key, left - 1));
        }
        let blinks = taken.map(|(key, _)| key).filter(|_| !same);
        // What it told before holds until it tells something else.
        let changed = profile.is_some() && before != profile.as_ref();
        if let Some(profile) = profile {
            if changed {
                log::info!(
                    "{board}: profile {}, Tachyon {}, brightness {:?}",
                    profile.id + 1,
                    if profile.tachyon { "on" } else { "off" },
                    profile.brightness
                );
            }
            self.legends.known.insert(board.clone(), profile);
        }
        if let Some(key) = blinks {
            self.signs.blink(vec![(board, key)], now);
        }
        if changed || blinks.is_some() {
            self.show_signs();
        }
        again.is_some()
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
            &[KeyW, KeyA, Space, MetaRight, Fn, ControlRight],
        );
        let named = |name: &str| KeyUse::Named(name.into());
        let cell = |i: usize| layout.keys[i].matrix;
        let map = vec![
            (cell(0), KeyUse::Key(0x52)), // the up arrow
            (cell(1), KeyUse::Key(0x04)), // A, as its cap says
            (cell(2), KeyUse::Key(0x28)),
            (cell(3), KeyUse::Key(0x65)),
            (cell(4), KeyUse::Key(0xE4)),
            (cell(5), named("Fn")),
            ((9, 9), named("Mute")),
        ];
        let on_cap = layout.keys[5].label.clone();
        let expected = [
            (KeyW, "\u{2191}".to_owned()),
            (MetaRight, "Menu".to_owned()),
            (Fn, on_cap),
            (ControlRight, "Fn".to_owned()),
        ];
        assert_eq!(labels(&layout, &map), Labels::from(expected));
        assert!(labels(&layout, &KeyMap::new()).is_empty());
        let typed = typing(&layout, &map);
        assert_eq!(typed.get(&ArrowUp), Some(&KeyW));
        assert_eq!(typed.get(&KeyA), Some(&KeyA));
        assert_eq!(typed.get(&KeyW), None);
        assert_eq!(name(F5), "F5");
        assert_eq!(name(Numpad4), "4");
    }
}
