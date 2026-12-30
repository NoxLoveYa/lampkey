//! What lies over every look: the keys of the `Fn` layer while `Fn` is held, the Caps Lock key while Caps Lock is on,
//! the keys that the keyboard's key lock turned off, and the blinking key of a profile just taken. All are off until the
//! settings turn them on.
//!
//! No keyboard can be asked which keys are locked. Each turn of the lock is heard, and a locked key that types after
//! all was not locked: that puts right what was missed.
//!
//! What the `Fn` layer holds comes from `fn-layer.json` beside `settings.json` when there is one. Otherwise the keyboard
//! is asked each time `Fn` goes down: the keys get the colours their user gave them there, or that of what they do when
//! the keyboard keeps no colours. For a board that does not tell, the map built in is used.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use led_core::{DeviceId, FnLayer, FnLight, FnUse, Frame, KeyId, Layout, Rgb};
use serde::Deserialize;

const BUILT_IN: &str = include_str!("fn-layer.json");

/// After a Caps Lock key moved, how long until Windows is asked again.
const CHECKS: [Duration; 3] = [
    Duration::from_millis(30),
    Duration::from_millis(120),
    Duration::from_millis(500),
];

/// How often a board that was asked for its layer is looked at for the answer.
const LOOK: Duration = Duration::from_millis(8);
/// A layer this fresh is not asked for again.
const FRESH: Duration = Duration::from_secs(2);

/// A profile's key blinks as a 60HE V2 (firmware of December 2026) has it: dark first, then white, and so on, each
/// for `BLINK`; after `BLINKS` the look is back.
const BLINK: Duration = Duration::from_millis(125);
const BLINKS: Duration = Duration::from_millis(900);

/// The keys that blink.
struct Blink {
    keys: Vec<(DeviceId, KeyId)>,
    start: Instant,
    /// How many times the light has changed since.
    step: u32,
}

impl Blink {
    fn next(&self) -> Instant {
        self.start + (BLINK * (self.step + 1)).min(BLINKS)
    }
}

type Keys = BTreeMap<KeyId, Rgb>;

/// The colour of a key on the `Fn` layer.
fn colour_of(light: FnLight) -> Rgb {
    let what = match light {
        FnLight::Colour(colour) => return colour,
        FnLight::Use(what) => what,
    };
    match what {
        FnUse::Function => Rgb::new(0x6A, 0x0D, 0xC8),
        FnUse::Navigate => Rgb::new(0xC8, 0x8C, 0x0D),
        FnUse::Arrow => Rgb::new(0x0D, 0xC3, 0xB4),
        FnUse::Profile => Rgb::new(0xC3, 0xC3, 0x0D),
        FnUse::Media => Rgb::new(0x0D, 0x0D, 0xC8),
        FnUse::Volume => Rgb::new(0x0D, 0xC8, 0x14),
        FnUse::Brightness => Rgb::new(0xC3, 0xC3, 0xC3),
        FnUse::Text => Rgb::new(0xFF, 0x1A, 0x4A),
        FnUse::Lock => Rgb::new(0xC8, 0x0D, 0x0D),
        FnUse::Other => Rgb::new(0xC8, 0x0D, 0x8C),
    }
}

/// Which key lies at each place of a board.
type Cells = HashMap<(u8, u8), KeyId>;

/// The layer of one board, as it was last told.
struct Told {
    /// `None` until it answers, and for good when it does not.
    keys: Option<Keys>,
    /// The answer that is on its way, and the key of each matrix cell.
    coming: Option<(Receiver<FnLayer>, Cells)>,
    asked: Instant,
}

#[derive(Debug, Deserialize)]
struct Map {
    /// What is left of the light of the other keys while `Fn` is held, 0 to 1.
    others: f32,
    keys: Keys,
}

pub struct Signs {
    map: Map,
    /// `map` is the user's own: no board is asked.
    own: bool,
    told: HashMap<DeviceId, Told>,
    pub fn_held: bool,
    show_fn: bool,
    /// The colour of the Caps Lock key while it is lit.
    caps: Option<Rgb>,
    /// What the locked keys are lit in, while they are shown.
    lock: Option<Rgb>,
    locked: HashMap<DeviceId, BTreeSet<KeyId>>,
    blink: Option<Blink>,
    /// When Caps Lock is asked about, the soonest last.
    checks: Vec<Instant>,
    /// When the boards that were asked are looked at next.
    look_at: Option<Instant>,
}

impl Signs {
    pub fn load(settings_file: Option<&Path>) -> Self {
        let own = settings_file
            .and_then(|f| std::fs::read_to_string(f.with_file_name("fn-layer.json")).ok())
            .and_then(|text| {
                serde_json::from_str(&text)
                    .inspect_err(|e| log::warn!("fn-layer.json is not used: {e}"))
                    .ok()
            });
        Self {
            own: own.is_some(),
            told: HashMap::new(),
            map: own.unwrap_or_else(|| {
                serde_json::from_str(BUILT_IN).expect("the built-in map parses")
            }),
            fn_held: false,
            show_fn: false,
            caps: None,
            lock: None,
            locked: HashMap::new(),
            blink: None,
            checks: Vec::new(),
            look_at: None,
        }
    }

    /// Sets what is shown; whether that is a change.
    pub fn show(&mut self, show_fn: bool, caps: Option<Rgb>, lock: Option<Rgb>) -> bool {
        let was = (self.show_fn, self.caps, self.lock);
        (self.show_fn, self.caps, self.lock) = (show_fn, caps, lock);
        was != (show_fn, caps, lock)
    }

    /// Ends the picture of the `Fn` layer; whether it was shown.
    pub fn hide_fn(&mut self) -> bool {
        std::mem::take(&mut self.show_fn)
    }

    /// The key lock of `board` was turned for `key`.
    pub fn lock_turned(&mut self, board: &DeviceId, key: KeyId) {
        let locked = self.locked.entry(board.clone()).or_default();
        if !locked.remove(&key) {
            locked.insert(key);
        }
    }

    /// The key that `at` gives for a board typed, so it is not locked there. Whether it was thought to be.
    pub fn works(&mut self, at: impl Fn(&DeviceId) -> KeyId) -> bool {
        let mut was = false;
        for (board, locked) in &mut self.locked {
            was |= locked.remove(&at(board));
        }
        was
    }

    /// Forgets the locks of the boards that are not to be kept.
    pub fn keep_locks(&mut self, keep: impl Fn(&DeviceId) -> bool) {
        self.locked.retain(|board, _| keep(board));
    }

    /// The key of the profile that was taken starts to blink, on each board.
    pub fn blink(&mut self, keys: Vec<(DeviceId, KeyId)>, now: Instant) {
        self.blink = Some(Blink {
            keys,
            start: now,
            step: 0,
        });
    }

    /// Whether the blinking key changed.
    pub fn take_blink(&mut self, now: Instant) -> bool {
        let Some(blink) = self.blink.as_mut().filter(|b| b.next() <= now) else {
            return false;
        };
        let since = now - blink.start;
        blink.step = (since.as_millis() / BLINK.as_millis()) as u32;
        if since >= BLINKS {
            self.blink = None;
        }
        true
    }

    /// `frame` of `board` with the signs over it; `keys` names its lights.
    pub fn over(&self, board: &DeviceId, frame: &Frame, keys: &[KeyId]) -> Frame {
        let mut out = frame.clone();
        let locked = self.locked.get(board).filter(|l| !l.is_empty());
        let layer = self.layer_of(board).filter(|_| self.show_fn);
        let others = self.map.others.clamp(0.0, 1.0);
        let dim = |c: u8| (f32::from(c) * others) as u8;
        for (light, key) in out.as_mut_slice().iter_mut().zip(keys) {
            if let Some(layer) = layer {
                *light = layer.get(key).copied().unwrap_or(Rgb::new(
                    dim(light.r),
                    dim(light.g),
                    dim(light.b),
                ));
            }
            if let Some(caps) = self.caps
                && *key == KeyId::CapsLock
            {
                *light = caps;
            }
            if let (Some(lock), Some(locked), None) = (self.lock, locked, layer)
                && locked.contains(key)
            {
                *light = lock;
            }
            if let Some(blink) = &self.blink
                && blink.keys.iter().any(|(b, k)| b == board && k == key)
            {
                *light = if blink.step % 2 == 0 {
                    Rgb::BLACK
                } else {
                    Rgb::WHITE
                };
            }
        }
        out
    }

    /// The keys of the layer. `None` leaves the look as it is: the user gave none a colour, or a board that never
    /// told is being asked (a wrong map must not flash).
    fn layer_of(&self, board: &DeviceId) -> Option<&Keys> {
        match self.told.get(board) {
            Some(Told {
                keys: Some(keys), ..
            }) => (!keys.is_empty()).then_some(keys),
            Some(Told {
                coming: Some(_), ..
            }) => None,
            _ => Some(&self.map.keys),
        }
    }

    /// Whether `board` is to be asked for its layer.
    pub fn wants_layer(&self, board: &DeviceId, now: Instant) -> bool {
        let fresh = |t: &Told| t.coming.is_some() || now < t.asked + FRESH;
        !self.own && !self.told.get(board).is_some_and(fresh)
    }

    /// What the boards told is to be asked again, however fresh.
    pub fn outdate_layers(&mut self) {
        for told in self.told.values_mut() {
            told.asked = told.asked.checked_sub(FRESH).unwrap_or(told.asked);
        }
    }

    /// `board` was asked, and will tell on `answer`.
    pub fn asked(
        &mut self,
        board: &DeviceId,
        layout: &Layout,
        answer: Receiver<FnLayer>,
        now: Instant,
    ) {
        let cells = layout.keys.iter().map(|k| (k.matrix, k.id)).collect();
        let keys = self.told.remove(board).and_then(|t| t.keys);
        let told = Told {
            keys,
            coming: Some((answer, cells)),
            asked: now,
        };
        self.told.insert(board.clone(), told);
        self.look_at.get_or_insert(now + LOOK);
    }

    /// Takes the answers that are there. Whether a layer that is shown changed.
    pub fn take_layers(&mut self, now: Instant) -> bool {
        if self.look_at.is_none_or(|at| at > now) {
            return false;
        }
        let mut changed = false;
        let mut waiting = false;
        for told in self.told.values_mut() {
            let Some((answer, cells)) = &told.coming else {
                continue;
            };
            match answer.try_recv() {
                Ok(layer) => {
                    let key = |(cell, light)| Some((*cells.get(&cell)?, colour_of(light)));
                    let keys: Keys = layer.into_iter().filter_map(key).collect();
                    changed |= told.keys.as_ref() != Some(&keys);
                    told.keys = Some(keys);
                }
                Err(TryRecvError::Empty) => {
                    waiting = true;
                    continue;
                }
                // It does not tell now: what it told before still holds, or else the map built in.
                Err(TryRecvError::Disconnected) => changed |= told.keys.is_none(),
            }
            told.coming = None;
        }
        self.look_at = waiting.then_some(now + LOOK);
        changed && self.show_fn
    }

    pub fn caps_moved(&mut self) {
        let now = Instant::now();
        self.checks = CHECKS.iter().rev().map(|d| now + *d).collect();
    }

    /// Another key was pressed at `now`. Windows can be set to end Caps Lock with Shift, and is as late with that, so
    /// a check follows the latest press: one due late enough already, or one more at the end. Further presses move that
    /// end one back and never the next one due, so fast typing piles up no checks and puts none off for ever.
    pub fn pressed(&mut self, now: Instant) {
        let due = now + CHECKS[1];
        if self.checks.first().is_some_and(|&last| last >= due) {
            return;
        }
        if self.checks.len() > 1 {
            self.checks.remove(0);
        }
        self.checks.insert(0, due);
    }

    /// No board can show the light: nothing is asked any more.
    pub fn cancel_checks(&mut self) {
        self.checks.clear();
    }

    /// When [`Self::take_check`], [`Self::take_layers`] or [`Self::take_blink`] has something to do.
    pub fn next_check(&self) -> Option<Instant> {
        let blink = self.blink.as_ref().map(Blink::next);
        let times = [self.next_caps(), self.look_at, blink];
        times.into_iter().flatten().min()
    }

    fn next_caps(&self) -> Option<Instant> {
        self.checks.last().copied()
    }

    /// Whether a check of Caps Lock is due; it is then done with.
    pub fn take_check(&mut self, now: Instant) -> bool {
        let due = self.next_caps().is_some_and(|at| at <= now);
        while self.next_caps().is_some_and(|at| at <= now) {
            self.checks.pop();
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: [KeyId; 3] = [KeyId::Digit1, KeyId::KeyZ, KeyId::CapsLock];

    const GREEN: Rgb = Rgb::new(0, 255, 0);

    fn board() -> DeviceId {
        DeviceId("fake:A".into())
    }

    fn over(signs: &Signs) -> Vec<Rgb> {
        let look = Frame::filled(3, Rgb::WHITE);
        signs.over(&board(), &look, &KEYS).into_vec()
    }

    fn shown(show_fn: bool, caps: Option<Rgb>) -> Vec<Rgb> {
        let mut signs = Signs::load(None);
        signs.show(show_fn, caps, None);
        over(&signs)
    }

    #[test]
    fn nothing_is_changed_until_a_sign_is_shown() {
        assert_eq!(shown(false, None), [Rgb::WHITE; 3]);
    }

    #[test]
    fn fn_lights_its_keys_and_dims_the_others() {
        let f1 = Rgb::new(0x6a, 0x0d, 0xc8);
        let dim = Rgb::new(30, 30, 30);
        assert_eq!(shown(true, None), [f1, dim, dim]);
    }

    #[test]
    fn a_check_follows_the_latest_press_and_typing_piles_up_none() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut caps = Signs::load(None);
        caps.pressed(at(0));
        caps.pressed(at(100)); // Shift, just before the queued check
        assert!(caps.take_check(at(120)));
        assert_eq!(
            caps.next_check(),
            Some(at(220)),
            "the press at 100 has its own"
        );

        let mut checked = 0;
        for press in 0..1000 {
            let now = at(300 + press * 10);
            checked += u32::from(caps.take_check(now));
            caps.pressed(now);
            assert!(caps.checks.len() <= 2, "{:?}", caps.checks.len());
        }
        assert!(checked >= 70, "typing puts them off: {checked}");
        let last = at(300 + 999 * 10);
        assert_eq!(caps.checks.first(), Some(&(last + CHECKS[1])));
    }

    #[test]
    fn caps_lock_lights_its_own_key_also_under_fn() {
        assert_eq!(shown(false, Some(GREEN)), [Rgb::WHITE, Rgb::WHITE, GREEN]);
        assert_eq!(shown(true, Some(GREEN))[2], GREEN);
        let mut signs = Signs::load(None);
        assert!(signs.show(false, Some(GREEN), None));
        assert!(!signs.show(false, Some(GREEN), None));
        assert!(
            signs.show(false, Some(Rgb::WHITE), None),
            "another colour is news"
        );
    }

    #[test]
    fn a_locked_key_shows_until_it_is_turned_on_or_types() {
        let mut signs = Signs::load(None);
        signs.lock_turned(&board(), KeyId::KeyZ);
        assert_eq!(over(&signs), [Rgb::WHITE; 3], "not turned on");
        signs.show(false, None, Some(Rgb::BLACK));
        let locked = [Rgb::WHITE, Rgb::BLACK, Rgb::WHITE];
        assert_eq!(over(&signs), locked);
        signs.show(false, None, Some(GREEN));
        assert_eq!(over(&signs), [Rgb::WHITE, GREEN, Rgb::WHITE]);

        signs.lock_turned(&board(), KeyId::KeyZ);
        assert_eq!(over(&signs), [Rgb::WHITE; 3], "on again");
        signs.lock_turned(&board(), KeyId::KeyZ);
        assert!(!signs.works(|_| KeyId::Digit1));
        assert!(signs.works(|_| KeyId::KeyZ), "a turn was missed");
        assert_eq!(over(&signs), [Rgb::WHITE; 3]);

        signs.lock_turned(&board(), KeyId::KeyZ);
        signs.keep_locks(|_| false);
        assert_eq!(over(&signs), [Rgb::WHITE; 3], "unplugged");
    }

    #[test]
    fn a_profile_key_blinks_and_stops() {
        let mut signs = Signs::load(None);
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let look = Frame::filled(3, GREEN);
        let key = |s: &Signs| s.over(&board(), &look, &KEYS)[1];
        signs.blink(vec![(board(), KeyId::KeyZ)], start);
        assert_eq!(key(&signs), Rgb::BLACK);
        assert_eq!(signs.over(&board(), &look, &KEYS)[0], GREEN);
        assert!(!signs.take_blink(at(124)));
        for (ms, colour) in [
            (125, Rgb::WHITE),
            (250, Rgb::BLACK),
            (375, Rgb::WHITE),
            (500, Rgb::BLACK),
            (625, Rgb::WHITE),
            (750, Rgb::BLACK),
            (875, Rgb::WHITE),
            (900, GREEN),
        ] {
            assert_eq!(signs.next_check(), Some(at(ms)));
            assert!(signs.take_blink(at(ms)));
            assert_eq!(key(&signs), colour, "after {ms} ms");
        }
        assert_eq!(signs.next_check(), None);
    }

    #[test]
    fn caps_lock_is_asked_about_a_few_times_and_then_no_more() {
        let mut signs = Signs::load(None);
        assert_eq!(signs.next_check(), None);
        signs.caps_moved();
        assert!(!signs.take_check(Instant::now()));
        assert!(signs.take_check(Instant::now() + CHECKS[0]));
        assert!(signs.next_check().is_some());
        assert!(signs.take_check(Instant::now() + CHECKS[2]));
        assert_eq!(signs.next_check(), None);
    }

    /// The three keys, at the cells (0, 0) to (0, 2).
    fn layout() -> Layout {
        crate::engine::fake::layout("three", led_core::LayoutVariant::Ansi, &KEYS)
    }

    #[test]
    fn what_a_board_tells_goes_before_the_map_built_in() {
        let built_in = shown(true, None);
        let mut signs = Signs::load(None);
        signs.show(true, None, None);
        let start = Instant::now();
        assert!(signs.wants_layer(&board(), start));

        let (tx, rx) = std::sync::mpsc::channel();
        signs.asked(&board(), &layout(), rx, start);
        assert!(!signs.wants_layer(&board(), start + FRESH), "it is asked");
        assert_eq!(over(&signs), [Rgb::WHITE; 3], "no wrong map meanwhile");
        assert!(!signs.take_layers(start + LOOK), "nothing yet");
        assert!(signs.next_check().is_some(), "it is looked at again");

        // The second key, and a cell where the board has no light.
        let layer = vec![
            ((0, 1), FnLight::Use(FnUse::Media)),
            ((9, 9), FnLight::Colour(GREEN)),
        ];
        tx.send(layer.clone()).unwrap();
        assert!(signs.take_layers(start + LOOK * 2));
        assert_eq!(signs.next_check(), None);
        let dim = Rgb::new(30, 30, 30);
        let told = [dim, colour_of(FnLight::Use(FnUse::Media)), dim];
        assert_eq!(over(&signs), told);

        // The same again is no change, and neither is a board that does not answer this time.
        assert!(!signs.wants_layer(&board(), start + FRESH / 2));
        signs.outdate_layers();
        assert!(signs.wants_layer(&board(), start), "another profile");
        let later = start + FRESH;
        for answer in [Some(layer), None] {
            assert!(signs.wants_layer(&board(), later));
            let (tx, rx) = std::sync::mpsc::channel();
            signs.asked(&board(), &layout(), rx, start);
            assert_eq!(over(&signs), told, "the last one until then");
            if let Some(layer) = answer {
                tx.send(layer).unwrap();
            }
            drop(tx);
            assert!(!signs.take_layers(later));
            assert_eq!(over(&signs), told);
        }

        // A profile without colours leaves the look alone.
        let (tx, rx) = std::sync::mpsc::channel();
        signs.asked(&board(), &layout(), rx, start);
        tx.send(vec![]).unwrap();
        assert!(signs.take_layers(later + LOOK));
        assert_eq!(over(&signs), [Rgb::WHITE; 3]);

        // One that never answered falls back.
        let mut signs = Signs::load(None);
        signs.show(true, None, None);
        signs.asked(&board(), &layout(), std::sync::mpsc::channel().1, start);
        assert!(signs.take_layers(start + LOOK));
        assert_eq!(over(&signs), built_in);
    }

    #[test]
    fn a_map_of_ones_own_replaces_the_built_in_one_and_a_broken_one_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let own = dir.path().join("fn-layer.json");
        std::fs::write(&own, r##"{"others":0,"keys":{}}"##).unwrap();
        let signs = Signs::load(Some(&settings));
        assert!(signs.map.keys.is_empty());
        assert!(!signs.wants_layer(&board(), Instant::now()));
        std::fs::write(&own, "{").unwrap();
        assert!(!Signs::load(Some(&settings)).map.keys.is_empty());
    }
}
