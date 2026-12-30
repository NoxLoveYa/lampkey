//! The keyboards go dim, and later dark, when no key was pressed for a while; the next key brings the light back, and
//! so do the mouse, the display and an unlock where the settings say so. The sleep mode of a Wooting does the same by
//! itself, but does not see to a light that a program sends.

use std::time::{Duration, Instant};

use led_core::{Settings, settings::SleepEffect};

use super::Struck;

/// What the idle times of the settings count in, outside tests.
pub const UNIT: Duration = Duration::from_secs(60);
/// What is left of the light while dim.
const DIM: f32 = 0.15;
/// A fade down takes this part of a unit, 2 s of a minute; the light comes back in a quarter of that.
const FADE_PART: u32 = 30;
/// Between two steps of a fade, on a board that takes frames that often.
pub const STEP: Duration = Duration::from_millis(16);
/// How often it is asked whether the mouse moved, while the light is down.
const ASK: Duration = Duration::from_millis(200);
/// Input this close after the last known one is that one: the clock of Windows moves in steps of up to 16 ms.
const SAME: Duration = Duration::from_millis(100);
/// How many units a key that is down counts with no word of it: no change of it, and Windows not saying it is held.
const HOLD: u32 = 10;
/// The part of a wave that one key takes to change.
const SOFT: f32 = 0.45;

/// A change of the light that is under way.
#[derive(Debug, Clone, Copy)]
struct Fade {
    /// Tells it from the one before.
    number: u32,
    from: f32,
    start: Instant,
    takes: Duration,
    /// 0 to 1.
    done: f32,
    /// It began in the middle of the one before.
    turns: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Full,
    Dim,
    Off,
}

pub struct Sleep {
    unit: Duration,
    /// The last sign of someone at the keyboard.
    seen: Instant,
    /// Where the light goes, or is.
    light: Light,
    fade: Option<Fade>,
    fades: u32,
    /// Changes when a fade ends or the light jumps: a frame made before holds another light.
    revision: u32,
    /// The key that is bringing the light back. `None`: something else does, or nothing.
    woke: Option<Struck>,
    /// When it was last asked whether the mouse moved.
    asked: Option<Instant>,
    /// Whether there is a keyboard to put to sleep. Without one nothing is timed or asked.
    attended: bool,
}

impl Sleep {
    pub fn new(unit: Duration) -> Self {
        Self {
            unit,
            seen: Instant::now(),
            light: Light::Full,
            fade: None,
            fades: 0,
            revision: 0,
            woke: None,
            asked: None,
            attended: true,
        }
    }

    /// Whether a keyboard is there to be lit. When the last one goes, the light is full again and every timer
    /// ends; the first one back finds it so, and the time starts anew.
    pub fn attend(&mut self, board: bool, now: Instant) {
        if board == self.attended {
            return;
        }
        self.attended = board;
        self.full_at_once();
        self.seen = now;
        self.asked = None;
    }

    /// The full light with no fade, whatever it was. Whether that changes anything.
    pub fn full_at_once(&mut self) -> bool {
        let changes = self.light != Light::Full || self.fade.is_some();
        if changes {
            self.light = Light::Full;
            self.fade = None;
            self.woke = None;
            self.revision = self.revision.wrapping_add(1);
        }
        changes
    }

    /// Tests move the time on by making all that happened older.
    #[cfg(test)]
    pub fn age(&mut self, by: Duration) {
        self.seen -= by;
        if let Some(fade) = &mut self.fade {
            fade.start -= by;
        }
        if let Some(asked) = &mut self.asked {
            *asked -= by;
        }
    }

    pub fn wanted(settings: &Settings) -> bool {
        settings.sleep && (settings.dim_after > 0 || settings.off_after > 0)
    }

    /// Out, with nothing left of the fade.
    pub fn dark(&self) -> bool {
        self.light == Light::Off && self.fade.is_none()
    }

    pub fn fading(&self) -> bool {
        self.fade.is_some()
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn woke(&self) -> Option<&Struck> {
        self.woke.as_ref()
    }

    /// What is left of every key's light, while all have the same: no fade is under way.
    pub fn even(&self) -> Option<f32> {
        self.fade.is_none().then(|| self.goal())
    }

    fn goal(&self) -> f32 {
        match self.light {
            Light::Full => 1.0,
            Light::Dim => DIM,
            Light::Off => 0.0,
        }
    }

    fn go(&mut self, light: Light, now: Instant) {
        if light == self.light {
            return;
        }
        let from = self.goal();
        log::info!(
            "sleep mode: the light goes from {:?} to {light:?}",
            self.light
        );
        self.light = light;
        if light != Light::Full {
            self.woke = None;
        }
        self.fades += 1;
        let down = self.unit / FADE_PART;
        self.fade = Some(Fade {
            number: self.fades,
            from,
            start: now,
            takes: if light == Light::Full { down / 4 } else { down },
            done: 0.0,
            turns: self.fade.is_some(),
        });
    }

    /// Ends a fade where it was going, when nothing is to move.
    pub fn settle(&mut self) {
        if self.fade.take().is_some() {
            self.woke = None;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Puts the fade where it stands at `now`: steps that nobody made a frame for are left out.
    pub fn advance(&mut self, now: Instant) {
        let Some(fade) = &mut self.fade else { return };
        let gone = now.saturating_duration_since(fade.start).as_secs_f32();
        let t = gone / fade.takes.as_secs_f32();
        if t >= 1.0 {
            self.fade = None;
            self.woke = None;
            self.revision = self.revision.wrapping_add(1);
            return;
        }
        fade.done = t;
    }

    /// Whether a key that is down still counts, when the last word of it came at `vouched`.
    pub fn holds(&self, vouched: Instant, now: Instant) -> bool {
        now < self.held_until(vouched)
    }

    /// Until when a key that is down counts with no word of it after `vouched`.
    pub fn held_until(&self, vouched: Instant) -> Instant {
        vouched + self.unit * HOLD
    }

    /// Someone is there, who pressed `key`. Whether the light must come back.
    pub fn seen(&mut self, now: Instant, key: Option<Struck>) -> bool {
        self.seen = now;
        let back = self.light != Light::Full;
        if back {
            self.woke = key;
        }
        self.go(Light::Full, now);
        back
    }

    /// When it is to be asked whether the mouse moved: as the light would go down, and again and again while it is
    /// down. `None`: never, or not before a key.
    pub fn next_ask(&self, settings: &Settings) -> Option<Instant> {
        if !self.attended || !settings.wake_mouse || !Self::wanted(settings) {
            return None;
        }
        match self.light {
            Light::Full => self.first_change(settings),
            Light::Dim | Light::Off => Some(self.asked.map_or(self.seen, |asked| asked + ASK)),
        }
    }

    /// The answer: the last input of any kind was `idle` ago. `None`: it cannot be told.
    pub fn answered(&mut self, idle: Option<Duration>, now: Instant) {
        self.asked = Some(now);
        let last = idle.and_then(|idle| now.checked_sub(idle));
        if let Some(last) = last.filter(|&last| last > self.seen + SAME) {
            self.seen(now, None);
            self.seen = last;
        }
    }

    fn first_change(&self, settings: &Settings) -> Option<Instant> {
        let dim = self.at(settings, settings.dim_after);
        let off = self.at(settings, settings.off_after);
        [dim, off].into_iter().flatten().min()
    }

    /// When someone has been away for `minutes`. `None`: never.
    fn at(&self, settings: &Settings, minutes: u8) -> Option<Instant> {
        (settings.sleep && minutes > 0).then(|| self.seen + self.unit * u32::from(minutes))
    }

    /// Brings the light in line with the time. `held`: a key is down, so someone is there.
    pub fn update(&mut self, settings: &Settings, held: bool, now: Instant) {
        if !self.attended {
            return;
        }
        if held {
            self.seen = now;
        }
        let due = |at: Option<Instant>| at.is_some_and(|at| at <= now);
        let light = if due(self.at(settings, settings.off_after)) {
            Light::Off
        } else if due(self.at(settings, settings.dim_after)) {
            Light::Dim
        } else {
            Light::Full
        };
        self.go(light, now);
        self.advance(now);
    }

    /// When the light changes next by itself, or a fade ends; the frames in between are the boards' own business.
    /// `None`: only a key changes it, and nothing is armed.
    pub fn next(&self, settings: &Settings) -> Option<Instant> {
        if !self.attended {
            return None;
        }
        let changes = match self.light {
            Light::Off => None,
            Light::Dim => self.at(settings, settings.off_after),
            Light::Full => self.first_change(settings),
        };
        [changes, self.fade.map(|f| f.start + f.takes)]
            .into_iter()
            .flatten()
            .min()
    }
}

/// When a key's turn comes in a fade, 0 to 1. `back`: the light comes. `from`: where the key that woke it lies, and
/// how far the farthest one is from there; without such a key the light comes from the center.
fn turn(effect: SleepEffect, place: Place, back: bool, from: Option<(Place, f32)>) -> f32 {
    let going = match effect {
        SleepEffect::Fade => return 0.0,
        SleepEffect::Key => {
            return match from {
                _ if !back => 0.0,
                Some((woke, farthest)) => place.to(woke) / farthest,
                None => place.out,
            };
        }
        SleepEffect::Center => 1.0 - place.out,
        SleepEffect::TopDown => place.down,
    };
    if back { 1.0 - going } else { going }
}

/// Where a key lies, for the effects.
#[derive(Debug, Clone, Copy)]
pub struct Place {
    /// From the top edge, 0, to the bottom one, 1.
    down: f32,
    /// From the center, 0, to a corner, 1.
    out: f32,
    /// The middle of the key, in key widths.
    at: [f32; 2],
}

impl Place {
    /// `rect`: x, y, width and height of the key; `size`: those of the board.
    pub fn new(rect: [f32; 4], size: [f32; 2]) -> Self {
        let (x, y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        let (w, h) = (size[0] / 2.0, size[1] / 2.0);
        Self {
            down: (y / size[1]).clamp(0.0, 1.0),
            out: ((x - w).hypot(y - h) / w.hypot(h)).clamp(0.0, 1.0),
            at: [x, y],
        }
    }

    fn to(self, other: Self) -> f32 {
        (self.at[0] - other.at[0]).hypot(self.at[1] - other.at[1])
    }
}

/// What the light of each key of one keyboard is multiplied with.
pub struct Levels {
    places: Vec<Place>,
    now: Vec<f32>,
    /// Those at the start of the fade under way, so a key in the middle of one turns it round without a jump.
    from: Vec<f32>,
    fade: u32,
}

impl Levels {
    pub fn new(places: Vec<Place>) -> Self {
        Self {
            places,
            now: Vec::new(),
            from: Vec::new(),
            fade: 0,
        }
    }

    /// `woke`: the light of the key that brought the light back, when this board has it.
    pub fn at(&mut self, sleep: &Sleep, effect: SleepEffect, woke: Option<usize>) -> &[f32] {
        let goal = sleep.goal();
        let Some(fade) = &sleep.fade else {
            self.now.clear();
            self.now.resize(self.places.len(), goal);
            return &self.now;
        };
        if self.fade != fade.number {
            // Turned round in the middle: each key goes on from where it is. Else all start alike, also on a board
            // that was not asked since an earlier fade.
            if !(fade.turns && self.fade.wrapping_add(1) == fade.number) {
                self.now.clear();
            }
            self.fade = fade.number;
            self.now.resize(self.places.len(), fade.from);
            self.from.clone_from(&self.now);
        }
        let back = sleep.light == Light::Full;
        let at_once = effect == SleepEffect::Fade || effect == SleepEffect::Key && !back;
        let soft = if at_once { 1.0 } else { SOFT };
        let from_key = woke.and_then(|i| self.places.get(i)).map(|&woke| {
            let far = self.places.iter().map(|p| p.to(woke));
            (woke, far.fold(f32::EPSILON, f32::max))
        });
        for ((now, from), place) in self.now.iter_mut().zip(&self.from).zip(&self.places) {
            let begins = turn(effect, *place, back, from_key) * (1.0 - soft);
            let t = ((fade.done - begins) / soft).clamp(0.0, 1.0);
            // Slow at both ends.
            *now = from + (goal - from) * t * t * (3.0 - 2.0 * t);
        }
        &self.now
    }
}

#[cfg(test)]
mod tests {
    use led_core::KeyId;

    use super::*;

    fn times(dim_after: u8, off_after: u8) -> Settings {
        Settings {
            sleep: true,
            dim_after,
            off_after,
            ..Settings::default()
        }
    }

    /// The light after each number of minutes.
    fn after(settings: &Settings, minutes: &[u32]) -> Vec<Light> {
        let mut sleep = Sleep::new(UNIT);
        let start = sleep.seen;
        let mut light = |&m| {
            sleep.update(settings, false, start + UNIT * m);
            sleep.light
        };
        minutes.iter().map(&mut light).collect()
    }

    #[test]
    fn it_dims_then_goes_out() {
        use Light::*;
        assert_eq!(after(&times(5, 10), &[4, 5, 9, 10]), [Full, Dim, Dim, Off]);
        assert_eq!(
            after(&times(5, 0), &[4, 5, 600]),
            [Full, Dim, Dim],
            "dim for ever"
        );
        assert_eq!(after(&times(0, 10), &[9, 10]), [Full, Off]);
        assert_eq!(after(&times(10, 5), &[4, 5, 10]), [Full, Off, Off]);
        assert_eq!(after(&times(0, 0), &[600]), [Full]);
        let mut off = times(5, 10);
        off.sleep = false;
        assert_eq!(after(&off, &[600]), [Full], "turned off");
    }

    #[test]
    fn a_key_brings_the_light_back_and_starts_the_time_anew() {
        let settings = times(5, 10);
        let mut sleep = Sleep::new(UNIT);
        let start = sleep.seen;
        sleep.update(&settings, false, start + UNIT * 12);
        sleep.update(&settings, false, start + UNIT * 12 + UNIT / FADE_PART);
        assert_eq!((sleep.light, sleep.next(&settings)), (Light::Off, None));
        assert!(sleep.dark());
        let now = start + UNIT * 13;
        let a = Struck::from(KeyId::KeyA);
        assert!(sleep.seen(now, Some(a.clone())));
        assert_eq!(sleep.woke(), Some(&a));
        assert!(
            !sleep.seen(now, Some(KeyId::KeyB.into())),
            "it is on its way already"
        );
        assert_eq!(sleep.next(&settings), Some(now + UNIT / FADE_PART / 4));
        assert_eq!(sleep.woke(), Some(&a), "the first one did it");
        sleep.update(&settings, false, now + UNIT / FADE_PART);
        assert!(!sleep.fading());
        assert_eq!(sleep.woke(), None, "done with once the light is back");
        assert_eq!(sleep.next(&settings), Some(now + UNIT * 5));
        sleep.update(&settings, true, now + UNIT * 6);
        assert_eq!(sleep.light, Light::Full, "a key is held");
        assert_eq!(sleep.next(&settings), Some(now + UNIT * 11));
        assert_eq!(sleep.next(&times(0, 0)), None);
    }

    #[test]
    fn the_mouse_keeps_the_light_and_brings_it_back_when_asked_to() {
        let mut settings = times(5, 10);
        let mut sleep = Sleep::new(UNIT);
        let start = sleep.seen;
        assert_eq!(sleep.next_ask(&settings), None, "turned off");
        settings.wake_mouse = true;
        assert_eq!(sleep.next_ask(&settings), Some(start + UNIT * 5));

        // It moved a minute before the light would go dim.
        let due = start + UNIT * 5;
        sleep.answered(Some(UNIT), due);
        sleep.update(&settings, false, due);
        assert_eq!(sleep.light, Light::Full);
        assert_eq!(sleep.next_ask(&settings), Some(due + UNIT * 4));

        // Then it did not. The same input, a tick of the clock off, is no news.
        let due = due + UNIT * 4;
        let tick = Duration::from_millis(16);
        sleep.answered(Some(UNIT * 5 - tick), due);
        sleep.update(&settings, false, due);
        assert_eq!(sleep.light, Light::Dim);
        assert_eq!(sleep.next_ask(&settings), Some(due + ASK));
        sleep.answered(None, due + ASK);
        assert_eq!(sleep.light, Light::Dim, "nothing can tell");

        let now = due + UNIT;
        sleep.answered(Some(tick), now);
        assert_eq!((sleep.light, sleep.woke()), (Light::Full, None));
        assert!(sleep.fading(), "the light is on its way");
    }

    /// Three rows of three keys.
    fn board() -> Levels {
        let key = |i: u8| [f32::from(i % 3), f32::from(i / 3), 1.0, 1.0];
        Levels::new((0..9).map(|i| Place::new(key(i), [3.0, 3.0])).collect())
    }

    #[test]
    fn every_effect_ends_and_turns_round_without_a_jump() {
        for effect in [
            SleepEffect::Fade,
            SleepEffect::Center,
            SleepEffect::TopDown,
            SleepEffect::Key,
        ] {
            let settings = times(5, 10);
            let (mut sleep, mut board) = (Sleep::new(UNIT), board());
            let dim = sleep.seen + UNIT * 5;
            let mut last = vec![1.0; 9];
            for ms in (0..2000).step_by(16) {
                sleep.update(&settings, false, dim + Duration::from_millis(ms));
                let now = board.at(&sleep, effect, None).to_vec();
                assert!(now.iter().zip(&last).all(|(n, l)| n <= l && l - n < 0.03));
                last = now;
            }
            sleep.update(&settings, false, dim + UNIT / FADE_PART);
            assert_eq!(board.at(&sleep, effect, None), [DIM; 9]);

            let off = sleep.seen + UNIT * 10;
            let key = off + Duration::from_millis(1000);
            sleep.update(&settings, false, off);
            board.at(&sleep, effect, None);
            sleep.update(&settings, false, key);
            let half = board.at(&sleep, effect, None).to_vec();
            assert!(!sleep.dark() && half.iter().any(|&l| l < DIM));
            sleep.seen(key, None);
            assert_eq!(board.at(&sleep, effect, None), half);
            sleep.update(&settings, false, key + Duration::from_millis(500));
            assert_eq!(board.at(&sleep, effect, None), [1.0; 9]);
        }
    }

    #[test]
    fn a_fade_that_follows_an_ended_one_starts_from_its_even_light() {
        let settings = times(5, 10);
        let (mut sleep, mut board) = (Sleep::new(UNIT), board());
        let dim = sleep.seen + UNIT * 5;
        sleep.update(&settings, false, dim);
        sleep.update(&settings, false, dim + Duration::from_millis(500));
        assert!(board.at(&sleep, SleepEffect::Fade, None)[0] > DIM);
        // It ends with no frame asked for, and the next one begins.
        sleep.update(&settings, false, dim + UNIT / FADE_PART);
        sleep.update(&settings, false, dim + UNIT * 5);
        assert_eq!(board.at(&sleep, SleepEffect::Fade, None), [DIM; 9]);
    }

    #[test]
    fn a_wave_comes_back_the_way_it_went() {
        // In the middle of going out from full, then of coming back.
        let middle = |effect| {
            let settings = times(0, 5);
            let (mut sleep, mut board) = (Sleep::new(UNIT), board());
            let off = sleep.seen + UNIT * 5;
            sleep.update(&settings, false, off);
            sleep.update(&settings, false, off + Duration::from_millis(1000));
            let goes = board.at(&sleep, effect, None).to_vec();
            sleep.update(&settings, false, off + UNIT / FADE_PART);
            board.at(&sleep, effect, None);
            sleep.seen(off + UNIT, None);
            sleep.update(&settings, false, off + UNIT + Duration::from_millis(250));
            (goes, board.at(&sleep, effect, None).to_vec())
        };
        let (goes, comes) = middle(SleepEffect::TopDown);
        assert!(
            goes[0] < goes[3] && goes[3] < goes[6],
            "the top first: {goes:?}"
        );
        assert!(
            comes[0] < comes[3] && comes[3] < comes[6],
            "the bottom first: {comes:?}"
        );
        let (goes, comes) = middle(SleepEffect::Center);
        assert!(
            goes[0] < goes[1] && goes[1] < goes[4],
            "the corners first: {goes:?}"
        );
        assert!(
            comes[0] < comes[1] && comes[1] < comes[4],
            "the center first: {comes:?}"
        );
        for effect in [SleepEffect::Fade, SleepEffect::Key] {
            let (goes, _) = middle(effect);
            assert!(goes.iter().all(|&l| l == goes[0]));
        }
        let (_, comes) = middle(SleepEffect::Key);
        assert!(
            comes[0] < comes[1] && comes[1] < comes[4],
            "no key: the center first"
        );
    }

    #[test]
    fn the_light_comes_from_the_key_that_was_pressed() {
        let settings = times(0, 5);
        let (mut sleep, mut board) = (Sleep::new(UNIT), board());
        let off = sleep.seen + UNIT * 5;
        sleep.update(&settings, false, off);
        sleep.update(&settings, false, off + UNIT / FADE_PART);
        board.at(&sleep, SleepEffect::Key, None);
        sleep.seen(off + UNIT, Some(KeyId::KeyA.into()));
        sleep.update(&settings, false, off + UNIT + Duration::from_millis(200));
        // The first key of the board: the top left one.
        let comes = board.at(&sleep, SleepEffect::Key, Some(0));
        assert!(comes[0] > comes[1] && comes[1] > comes[2], "{comes:?}");
        assert!(comes[0] > comes[4] && comes[4] > comes[8], "{comes:?}");
        assert_eq!(comes[1], comes[3], "round");
    }
}
