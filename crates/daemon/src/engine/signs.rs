//! What lies over every look, each over the ones before it: the keys of the `Fn` layer on the board where `Fn` is held,
//! the keys that a board's own key lock turned off, the Caps Lock key while Caps Lock is on, and for a moment the
//! blinking key of the profile a board was just switched to. All are off until the settings turn them on.
//!
//! What is locked, and on which board `Fn` is held, is what the input window says, by the board's USB ids: no keyboard
//! can be asked.
//!
//! What the `Fn` layer holds comes from `fn-layer.json` beside `settings.json` when there is one, read each time the
//! light for the layer is turned on. Otherwise the keyboard is asked as `Fn` goes down: the keys get the colours their
//! user gave them there, or that of what they do when the keyboard keeps no colours. For a board that does not tell,
//! the map built in is used.

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use led_core::{Cells, DeviceId, FnLayer, FnLight, FnUse, Frame, KeyId, Layout, Rgb};
use serde::Deserialize;

const BUILT_IN: &str = include_str!("fn-layer.json");
/// The most that is read of a `fn-layer.json`.
const MAP_LIMIT: usize = 64 * 1024;

/// After a Caps Lock key moved, how long until Windows is asked again.
const CHECKS: [Duration; 3] = [
    Duration::from_millis(30),
    Duration::from_millis(120),
    Duration::from_millis(500),
];

/// A layer this fresh is not asked for again.
const FRESH: Duration = Duration::from_secs(2);

/// The key of a new profile blinks as a 60HE V2 (firmware of December 2026) has it: black, then white, and so on, each
/// for `PHASE`, and after `BLINK` the look is back. That is 4 flashes a second, over the limit of 3 that presets are
/// held to (`docs/PRESETS.md`). It stands: it is one small key, for under a second, after a press of its user, and it
/// is what the keyboard does by itself.
const PHASE: Duration = Duration::from_millis(125);
const BLINK: Duration = Duration::from_millis(900);

/// A key that blinks.
struct Blink {
    /// The matrix place of its switch: every light of the switch blinks.
    at: (u8, u8),
    start: Instant,
    /// How many phases have passed.
    phase: u32,
}

impl Blink {
    fn next(&self) -> Instant {
        self.start + (PHASE * (self.phase + 1)).min(BLINK)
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

/// The layer of one board, as it was last asked for.
struct Told {
    /// The layout it was asked for.
    layout: String,
    /// `None`: it has never told, and the map built in stands for it.
    keys: Option<Keys>,
    asked: Instant,
}

#[derive(Debug, Deserialize)]
struct Map {
    /// What is left of the light of the other keys while `Fn` is held, 0 to 1.
    others: f32,
    keys: Keys,
    /// There is a `fn-layer.json`: no board is asked.
    #[serde(skip)]
    own: bool,
}

fn built_in() -> Map {
    serde_json::from_str(BUILT_IN).expect("the built-in map parses")
}

/// The user's map in `file`, or else the one built in. A file that is there and cannot be used still says that no
/// board is to be asked.
fn read_map(file: Option<&Path>) -> Map {
    let Some(file) = file else {
        return built_in();
    };
    let read = catalog::read_limited(file, MAP_LIMIT)
        .and_then(|bytes| Ok(serde_json::from_slice::<Map>(&bytes)?));
    match read {
        Ok(map) => Map { own: true, ..map },
        Err(e) if e.kind() == io::ErrorKind::NotFound => built_in(),
        Err(e) => {
            log::warn!("fn-layer.json is not used, and no keyboard is asked for its Fn layer: {e}");
            Map {
                own: true,
                ..built_in()
            }
        }
    }
}

#[derive(Default)]
pub struct Signs {
    /// Where the user's map would be.
    map_file: Option<PathBuf>,
    /// `Some` while the light for the `Fn` layer is on.
    map: Option<Map>,
    told: HashMap<DeviceId, Told>,
    /// The boards whose `Fn` is held, by the USB ids their provider reports, each with when that stops counting, as
    /// its release may be lost; `None`: it has.
    fn_held: HashMap<(u16, u16), Option<Instant>>,
    /// The colour of the Caps Lock key while it is lit.
    caps: Option<Rgb>,
    /// What the locked keys are lit in, while they are shown.
    lock: Option<Rgb>,
    /// The places whose keys are locked, by the USB ids of their board as its provider reports them. No empty set.
    locked: HashMap<(u16, u16), Cells>,
    /// One for a board at most.
    blinks: HashMap<DeviceId, Blink>,
    /// When Windows is asked about Caps Lock, the soonest last.
    checks: Vec<Instant>,
}

impl Signs {
    pub fn new(settings_file: Option<&Path>) -> Self {
        Self {
            map_file: settings_file.map(|f| f.with_file_name("fn-layer.json")),
            ..Self::default()
        }
    }

    /// Takes the setting of the light for the `Fn` layer. Each time it goes on the user's map is read anew; while it is
    /// off nothing is read or kept.
    pub fn use_fn_layer(&mut self, on: bool) {
        if !on {
            self.map = None;
            self.told.clear();
        } else if self.map.is_none() {
            self.map = Some(read_map(self.map_file.as_deref()));
        }
    }

    /// Sets what is shown of Caps Lock and of the locked keys; whether that is a change.
    pub fn show(&mut self, caps: Option<Rgb>, lock: Option<Rgb>) -> bool {
        let was = (self.caps, self.lock);
        (self.caps, self.lock) = (caps, lock);
        was != (caps, lock)
    }

    /// Takes the boards whose `Fn` is held, all of them; one that is new counts until `until`. Returns the new ones.
    pub fn hold_fn(&mut self, boards: Vec<(u16, u16)>, until: Instant) -> Vec<(u16, u16)> {
        let was = std::mem::take(&mut self.fn_held);
        let mut new = Vec::new();
        for board in boards {
            let known = was.get(&board).copied();
            if known.is_none() {
                new.push(board);
            }
            self.fn_held.insert(board, known.unwrap_or(Some(until)));
        }
        new
    }

    /// No board's `Fn` counts as held any more; whether one did.
    pub fn release_fn(&mut self) -> bool {
        let held = self.fn_down();
        self.fn_held.clear();
        held
    }

    /// Whether `Fn` counts as held on some board.
    pub fn fn_down(&self) -> bool {
        self.fn_held.values().any(Option::is_some)
    }

    pub fn fn_down_on(&self, board: (u16, u16)) -> bool {
        self.fn_held.get(&board).is_some_and(Option::is_some)
    }

    /// When [`Self::expire_fn`] has something to do.
    pub fn next_fn_release(&self) -> Option<Instant> {
        self.fn_held.values().flatten().min().copied()
    }

    /// Gives up on the releases that are overdue at `now`; whether there were any.
    pub fn expire_fn(&mut self, now: Instant) -> bool {
        let mut any = false;
        for until in self.fn_held.values_mut() {
            if until.is_some_and(|at| at <= now) {
                *until = None;
                any = true;
            }
        }
        any
    }

    /// Tests move the time on by making all that happened older.
    #[cfg(test)]
    pub fn age(&mut self, by: Duration) {
        for until in self.fn_held.values_mut().flatten() {
            *until -= by;
        }
    }

    /// Replaces what is locked, by the USB ids of each board. Whether that is a change.
    pub fn set_locks(&mut self, mut locked: HashMap<(u16, u16), Cells>) -> bool {
        locked.retain(|_, cells| !cells.is_empty());
        let changed = locked != self.locked;
        self.locked = locked;
        changed
    }

    pub fn forget_locks(&mut self) {
        self.locked.clear();
    }

    /// Whether some board has a locked key to show.
    pub fn locking(&self) -> bool {
        self.lock.is_some() && !self.locked.is_empty()
    }

    /// The key whose switch is at `at` on `id` starts to blink; one that blinked there stops.
    pub fn blink(&mut self, id: &DeviceId, at: (u8, u8), now: Instant) {
        let blink = Blink {
            at,
            start: now,
            phase: 0,
        };
        self.blinks.insert(id.clone(), blink);
    }

    /// Whether a key of `id` blinked.
    pub fn stop_blink(&mut self, id: &DeviceId) -> bool {
        self.blinks.remove(id).is_some()
    }

    /// Whether a key blinked.
    pub fn stop_blinks(&mut self) -> bool {
        let any = !self.blinks.is_empty();
        self.blinks.clear();
        any
    }

    /// When [`Self::take_blink`] has something to do.
    pub fn next_blink(&self) -> Option<Instant> {
        self.blinks.values().map(Blink::next).min()
    }

    /// Moves the blinking keys on to `now` and drops those that are done; whether one changed.
    pub fn take_blink(&mut self, now: Instant) -> bool {
        let mut changed = false;
        self.blinks.retain(|_, blink| {
            if now < blink.next() {
                return true;
            }
            changed = true;
            let since = now.saturating_duration_since(blink.start);
            blink.phase = (since.as_millis() / PHASE.as_millis()) as u32;
            since < BLINK
        });
        changed
    }

    /// `frame` of `id` with the signs over it, and as it is while there are none. `keys` names its lights and `switches`
    /// gives the matrix place of each one's switch. `board` is whose locks it shows and `layer` whose `Fn` layer, `None`
    /// for none.
    pub fn over<'a>(
        &self,
        id: &DeviceId,
        board: Option<(u16, u16)>,
        layer: Option<&DeviceId>,
        frame: &'a Frame,
        keys: &[KeyId],
        switches: &[(u8, u8)],
    ) -> Cow<'a, Frame> {
        let locked = self
            .lock
            .zip(board.and_then(|board| self.locked.get(&board)));
        let layer = layer.and_then(|board| self.layer_of(board));
        let blink = self.blinks.get(id);
        if self.caps.is_none() && locked.is_none() && layer.is_none() && blink.is_none() {
            return Cow::Borrowed(frame);
        }
        let mut out = frame.clone();
        let lights = out.as_mut_slice().iter_mut().zip(keys).zip(switches);
        for ((light, key), at) in lights {
            if let Some((lit, others)) = layer {
                let dim = |c: u8| (f32::from(c) * others) as u8;
                let dimmed = Rgb::new(dim(light.r), dim(light.g), dim(light.b));
                // A light of a space bar that the user's map does not name reads `Space`.
                *light = led_core::key::lookup(lit, *key).copied().unwrap_or(dimmed);
            }
            if let Some((lock, cells)) = locked
                && cells.contains(*at)
            {
                *light = lock;
            }
            if let Some(caps) = self.caps
                && *key == KeyId::CapsLock
            {
                *light = caps;
            }
            if let Some(blink) = blink.filter(|b| b.at == *at) {
                *light = if blink.phase % 2 == 0 {
                    Rgb::BLACK
                } else {
                    Rgb::WHITE
                };
            }
        }
        Cow::Owned(out)
    }

    /// The keys of the layer and what is left of the light of the others. `None` leaves the look as it is: the light
    /// for the layer is off, or the user gave none of its keys a colour.
    fn layer_of(&self, board: &DeviceId) -> Option<(&Keys, f32)> {
        let map = self.map.as_ref()?;
        let keys = match self.told.get(board).and_then(|t| t.keys.as_ref()) {
            Some(told) if told.is_empty() => return None,
            Some(told) => told,
            None => &map.keys,
        };
        Some((keys, map.others.clamp(0.0, 1.0)))
    }

    /// Whether `board` is to be asked for its layer.
    pub fn wants_layer(&self, board: &DeviceId, now: Instant) -> bool {
        let fresh = |t: &Told| now < t.asked + FRESH;
        self.map.as_ref().is_some_and(|map| !map.own) && !self.told.get(board).is_some_and(fresh)
    }

    /// Whether `board` has told its layer, or failed to.
    pub fn knows(&self, board: &DeviceId) -> bool {
        self.told.contains_key(board)
    }

    /// What `board`, with the layout `layout`, answered to a question put at `asked`. `None`: it did not tell this
    /// time, and what it told before still holds.
    pub fn told(
        &mut self,
        board: &DeviceId,
        layout: &Layout,
        answer: Option<FnLayer>,
        asked: Instant,
    ) {
        let keys = match answer {
            Some(layer) => {
                let lit: HashMap<_, _> = layer.into_iter().collect();
                // The lights under a space bar share a switch: what that does is told at its place, where one of them
                // may sit, or none. A colour told where a light sits is that light's alone.
                let shared = |at| {
                    let light = lit.get(&at)?;
                    let own_of_one = matches!(light, FnLight::Colour(_))
                        && layout.keys.iter().any(|k| k.matrix == at);
                    (!own_of_one).then_some(light)
                };
                let keys = layout.keys.iter().zip(layout.switches());
                let told = keys.filter_map(|(key, switch)| {
                    let light = lit.get(&key.matrix).or_else(|| shared(switch))?;
                    Some((key.id, colour_of(*light)))
                });
                Some(told.collect())
            }
            None => self.told.remove(board).and_then(|t| t.keys),
        };
        let told = Told {
            layout: layout.id.clone(),
            keys,
            asked,
        };
        self.told.insert(board.clone(), told);
    }

    /// Forgets the layers of the boards that `keep` does not take, given each with the layout it was asked for.
    pub fn retain_layers(&mut self, keep: impl Fn(&DeviceId, &str) -> bool) {
        self.told.retain(|board, told| keep(board, &told.layout));
    }

    pub fn forget_layer(&mut self, board: &DeviceId) {
        self.told.remove(board);
    }

    pub fn caps_moved(&mut self, now: Instant) {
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

    /// When [`Self::take_check`] has something to do.
    pub fn next_check(&self) -> Option<Instant> {
        self.checks.last().copied()
    }

    /// Whether a check of Caps Lock is due; it is then done with.
    pub fn take_check(&mut self, now: Instant) -> bool {
        let due = self.next_check().is_some_and(|at| at <= now);
        while self.next_check().is_some_and(|at| at <= now) {
            self.checks.pop();
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEYS: [KeyId; 3] = [KeyId::Digit1, KeyId::KeyZ, KeyId::CapsLock];
    const PLACES: [(u8, u8); 3] = [(1, 1), (4, 2), (3, 0)];
    const GREEN: Rgb = Rgb::new(0, 255, 0);
    const BOARD: (u16, u16) = (0x31E3, 0x1320);
    /// What `Fn` gives `Digit1` in the map built in, and what it leaves of white.
    const F1: Rgb = Rgb::new(0x6a, 0x0d, 0xc8);
    const DIM: Rgb = Rgb::new(30, 30, 30);

    fn board() -> DeviceId {
        DeviceId("test:a".into())
    }

    /// The three keys, at the cells (0, 0) to (0, 2).
    fn layout() -> Layout {
        crate::engine::fake::layout("three", led_core::LayoutVariant::Ansi, &KEYS)
    }

    fn with_fn_layer() -> Signs {
        let mut signs = Signs::default();
        signs.use_fn_layer(true);
        signs
    }

    fn over(signs: &Signs) -> Vec<Rgb> {
        let look = Frame::filled(3, Rgb::WHITE);
        let shown = signs.over(&board(), Some(BOARD), None, &look, &KEYS, &PLACES);
        shown.into_owned().into_vec()
    }

    /// [`over`] while the board shows its `Fn` layer.
    fn over_fn(signs: &Signs) -> Vec<Rgb> {
        let look = Frame::filled(3, Rgb::WHITE);
        let shown = signs.over(&board(), Some(BOARD), Some(&board()), &look, &KEYS, &PLACES);
        shown.into_owned().into_vec()
    }

    fn locks(places: &[(u8, u8)]) -> HashMap<(u16, u16), Cells> {
        let mut cells = Cells::default();
        places.iter().for_each(|&at| cells.insert(at));
        HashMap::from([(BOARD, cells)])
    }

    #[test]
    fn nothing_is_changed_until_a_sign_is_shown() {
        assert_eq!(over(&with_fn_layer()), [Rgb::WHITE; 3]);
    }

    #[test]
    fn fn_lights_its_keys_and_dims_the_others() {
        assert_eq!(over_fn(&with_fn_layer()), [F1, DIM, DIM]);
    }

    #[test]
    fn caps_lock_goes_over_a_locked_key_and_that_over_the_fn_layer() {
        let mut signs = with_fn_layer();
        signs.show(None, Some(Rgb::BLACK));
        // One locked key with a function on the layer, one without.
        signs.set_locks(locks(&PLACES[..2]));
        assert_eq!(over_fn(&signs), [Rgb::BLACK, Rgb::BLACK, DIM]);
        signs.set_locks(locks(&PLACES));
        signs.show(Some(GREEN), Some(Rgb::BLACK));
        assert_eq!(over_fn(&signs), [Rgb::BLACK, Rgb::BLACK, GREEN]);
    }

    #[test]
    fn a_check_follows_the_latest_press_and_typing_piles_up_none() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut caps = Signs::default();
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
    fn caps_lock_lights_its_own_key() {
        let mut signs = Signs::default();
        assert!(signs.show(Some(GREEN), None));
        assert_eq!(over(&signs), [Rgb::WHITE, Rgb::WHITE, GREEN]);
        assert!(!signs.show(Some(GREEN), None));
        assert!(signs.show(Some(Rgb::WHITE), None), "another colour is news");
    }

    #[test]
    fn locked_places_show_over_their_own_board_and_only_while_the_light_is_on() {
        let mut signs = Signs::default();
        let look = Frame::filled(3, Rgb::WHITE);
        assert!(signs.set_locks(locks(&PLACES[1..2])));
        assert!(!signs.set_locks(locks(&PLACES[1..2])), "no change");
        let off = signs.over(&board(), Some(BOARD), None, &look, &KEYS, &PLACES);
        assert!(matches!(off, Cow::Borrowed(_)), "not even a copy");
        signs.show(None, Some(Rgb::BLACK));
        assert_eq!(over(&signs), [Rgb::WHITE, Rgb::BLACK, Rgb::WHITE]);
        signs.show(None, Some(GREEN));
        assert_eq!(over(&signs), [Rgb::WHITE, GREEN, Rgb::WHITE]);
        for other in [None, Some((0x31E3, 0x1400))] {
            let shown = signs.over(&board(), other, None, &look, &KEYS, &PLACES);
            assert_eq!(*shown, look, "{other:?}");
        }
        assert!(signs.set_locks(locks(&[])));
        assert!(!signs.locking());
        assert_eq!(over(&signs), [Rgb::WHITE; 3]);
    }

    #[test]
    fn a_blinking_key_goes_over_the_other_signs_and_stops() {
        let mut signs = with_fn_layer();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        signs.show(Some(GREEN), Some(Rgb::BLACK));
        signs.set_locks(locks(&PLACES));
        // The Caps Lock key, which is locked, lit and on a board that shows its `Fn` layer.
        signs.blink(&board(), PLACES[2], start);
        let key = |signs: &Signs| over_fn(signs)[2];
        assert_eq!(key(&signs), Rgb::BLACK);
        assert_eq!(
            over_fn(&signs)[..2],
            [Rgb::BLACK; 2],
            "the others do not blink"
        );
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
            assert_eq!(signs.next_blink(), Some(at(ms)));
            assert!(signs.take_blink(at(ms)));
            assert_eq!(key(&signs), colour, "after {ms} ms");
        }
        assert_eq!(signs.next_blink(), None, "no timer stays");

        // Another one on the same board takes its place, and a wake that comes late skips to where it is by then.
        signs.blink(&board(), PLACES[0], at(1000));
        signs.blink(&board(), PLACES[1], at(1010));
        assert!(signs.take_blink(at(1500)));
        assert_eq!(over(&signs), [Rgb::BLACK, Rgb::WHITE, GREEN]);
        assert!(signs.take_blink(at(5000)));
        assert_eq!(signs.next_blink(), None);
    }

    #[test]
    fn caps_lock_is_asked_about_a_few_times_and_then_no_more() {
        let start = Instant::now();
        let mut signs = Signs::default();
        assert_eq!(signs.next_check(), None);
        signs.caps_moved(start);
        assert!(!signs.take_check(start));
        assert!(signs.take_check(start + CHECKS[0]));
        assert!(signs.next_check().is_some());
        assert!(signs.take_check(start + CHECKS[2]));
        assert_eq!(signs.next_check(), None);
    }

    #[test]
    fn what_a_board_tells_goes_before_the_map_built_in() {
        let mut signs = with_fn_layer();
        let built_in = over_fn(&signs);
        let start = Instant::now();
        assert!(signs.wants_layer(&board(), start));

        // The second key, and a cell where the board has no light.
        let layer = vec![
            ((0, 1), FnLight::Use(FnUse::Media)),
            ((9, 9), FnLight::Colour(GREEN)),
        ];
        signs.told(&board(), &layout(), Some(layer), start);
        let told = [DIM, colour_of(FnLight::Use(FnUse::Media)), DIM];
        assert_eq!(over_fn(&signs), told);
        assert!(!signs.wants_layer(&board(), start + FRESH / 2));
        assert!(signs.wants_layer(&board(), start + FRESH));
        signs.told(&board(), &layout(), None, start + FRESH);
        assert_eq!(
            over_fn(&signs),
            told,
            "it did not answer: the last one holds"
        );

        // A profile without colours leaves the look alone.
        signs.told(&board(), &layout(), Some(Vec::new()), start);
        assert_eq!(over_fn(&signs), [Rgb::WHITE; 3]);

        // One that never answered falls back.
        signs.forget_layer(&board());
        signs.told(&board(), &layout(), None, start);
        assert_eq!(over_fn(&signs), built_in);
    }

    /// A space bar of `lights`, each at its place, `Space.n` at `(5, 3 + n)`; the bar's switch is at `(5, 6)`.
    fn space_bar(lights: &[u8]) -> Layout {
        let keys: Vec<KeyId> = lights.iter().map(|&n| KeyId::SpaceLed(n)).collect();
        let mut bar = crate::engine::fake::layout("bar", led_core::LayoutVariant::Ansi, &keys);
        for (key, n) in bar.keys.iter_mut().zip(lights) {
            key.matrix = (5, 3 + n);
        }
        bar
    }

    /// What `signs` show of a white bar while `Fn` is held.
    fn over_bar(signs: &Signs, bar: &Layout) -> Vec<Rgb> {
        let look = Frame::filled(bar.keys.len(), Rgb::WHITE);
        let keys: Vec<KeyId> = bar.keys.iter().map(|k| k.id).collect();
        let places: Vec<_> = bar.switches().collect();
        let shown = signs.over(&board(), Some(BOARD), Some(&board()), &look, &keys, &places);
        shown.into_owned().into_vec()
    }

    #[test]
    fn a_binding_of_the_space_switch_lights_the_bar_and_a_colour_of_one_light_that_one() {
        let mut signs = with_fn_layer();
        let used = colour_of(FnLight::Use(FnUse::Media));
        let binding = ((5, 6), FnLight::Use(FnUse::Media));
        let own = ((5, 4), FnLight::Colour(GREEN));
        let tell = |signs: &mut Signs, bar: &Layout, layer: &[((u8, u8), FnLight)]| {
            signs.told(&board(), bar, Some(layer.to_vec()), Instant::now());
            over_bar(signs, bar)
        };
        // Four lights: none sits where the switch is.
        let four = space_bar(&[1, 2, 4, 5]);
        assert_eq!(tell(&mut signs, &four, &[binding]), [used; 4]);
        assert_eq!(
            tell(&mut signs, &four, &[binding, own]),
            [GREEN, used, used, used]
        );
        // Five: the middle one does, and its colour is no other's.
        let five = space_bar(&[1, 2, 3, 4, 5]);
        assert_eq!(tell(&mut signs, &five, &[binding]), [used; 5]);
        let middle = ((5, 6), FnLight::Colour(GREEN));
        assert_eq!(
            tell(&mut signs, &five, &[middle]),
            [DIM, DIM, GREEN, DIM, DIM]
        );
    }

    #[test]
    fn a_map_of_ones_own_that_names_the_space_bar_lights_each_light_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let own = r##"{"others":0,"keys":{"Space":"#00ff00","Space.2":"#ffffff"}}"##;
        std::fs::write(dir.path().join("fn-layer.json"), own).unwrap();
        let mut signs = Signs::new(Some(&dir.path().join("settings.json")));
        signs.use_fn_layer(true);
        assert_eq!(
            over_bar(&signs, &space_bar(&[1, 2, 4, 5])),
            [GREEN, Rgb::WHITE, GREEN, GREEN]
        );
    }

    #[test]
    fn a_map_of_ones_own_is_read_as_the_light_goes_on_and_a_bad_one_asks_no_board() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let own = dir.path().join("fn-layer.json");
        let start = Instant::now();
        let mut signs = Signs::new(Some(&settings));
        let mut turned_on = |text: Option<&str>| {
            match text {
                Some(text) => std::fs::write(&own, text).unwrap(),
                None => std::fs::remove_file(&own).unwrap(),
            }
            signs.use_fn_layer(false);
            signs.use_fn_layer(true);
            (over_fn(&signs), signs.wants_layer(&board(), start))
        };

        let empty = r##"{"others":0,"keys":{}}"##;
        assert_eq!(turned_on(Some(empty)), ([Rgb::BLACK; 3].to_vec(), false));
        let built_in = vec![F1, DIM, DIM];
        assert_eq!(turned_on(Some("{")), (built_in.clone(), false));
        // Good but for its size.
        let big = format!("{empty}{}", " ".repeat(MAP_LIMIT));
        assert_eq!(turned_on(Some(&big)), (built_in.clone(), false));
        assert_eq!(turned_on(None), (built_in, true), "no file: ask");

        // Read as it goes on, not while it stays on.
        std::fs::write(&own, empty).unwrap();
        signs.use_fn_layer(true);
        assert!(signs.wants_layer(&board(), start));
    }
}
