//! What the hands do while a stack is played: nothing, one key on a board at rest, keys one after another, or typing.

use led_core::{KeyState, Layout};

use super::measure::SECOND;

/// What the hands were doing when a flash was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hands {
    /// Nobody typing.
    Off,
    /// One key pressed once, or held, on a board at rest.
    OneKey,
    /// One key after another, seconds apart, each on what the ones before left.
    InTurn,
    /// Ten presses a second.
    Fast,
    /// One key tapped three times a second.
    Tapping,
    /// One key held, moments after fast typing.
    Holding,
    /// Eight keys held at once.
    Palm,
}

/// The hands of one run.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Play {
    Nobody,
    /// One press on a board at rest: the slot, and for how many frames it is down.
    Press {
        slot: usize,
        down: usize,
    },
    InTurn,
    Typing,
}

/// The slots that go down or up in one frame.
pub(super) type Strokes = Vec<(usize, KeyState)>;

/// A typing pattern: its name, what it is, and the strokes in frame `f` of it on a board of `n` keys.
type Pattern = (&'static str, Hands, fn(usize, usize) -> Strokes);

/// `count` presses, `per_second`, the key up again after 4 frames.
fn taps(f: usize, per_second: f32, slot: impl Fn(usize) -> usize) -> Strokes {
    let step = 60.0 / per_second;
    let mut out = Vec::new();
    for (back, state) in [(0, KeyState::Down), (TAP, KeyState::Up)] {
        if let Some(at) = f.checked_sub(back) {
            let i = (at as f32 / step).ceil() as usize;
            if (i as f32 * step) as usize == at {
                out.push((slot(i), state));
            }
        }
    }
    out
}

/// Fast typing: ten presses a second, each key at most three times in one. Eight keys within 100 ms are a palm.
const PATTERNS: [Pattern; 6] = [
    ("typing along a row", Hands::Fast, |f, n| {
        taps(f, 10.0, |i| (15 + i % 10) % n)
    }),
    ("typing everywhere", Hands::Fast, |f, n| {
        taps(f, 10.0, |i| (i * 23 + 5) % n)
    }),
    ("typing on four keys", Hands::Fast, |f, n| {
        taps(f, 10.0, |i| (30 + i % 4) % n)
    }),
    ("one key tapped", Hands::Tapping, |f, n| {
        taps(f, 3.0, |_| 30 % n)
    }),
    ("one key held", Hands::Holding, |f, n| {
        if f == 1 {
            vec![(32 % n, KeyState::Down)]
        } else if f == 240 {
            vec![(32 % n, KeyState::Up)]
        } else {
            Vec::new()
        }
    }),
    ("eight keys held", Hands::Palm, |f, n| match f {
        1..=8 => vec![((10 + (f - 1) * 6) % n, KeyState::Down)],
        200..=207 => vec![((10 + (f - 200) * 6) % n, KeyState::Up)],
        _ => Vec::new(),
    }),
];

/// Frames of a pattern, and of the pause after it.
const PLAYED: usize = 240;
const PAUSE: usize = 180;

/// The frames a key is down in a single press.
pub(super) const TAP: usize = 4;
/// The frame of a press on a board at rest.
pub(super) const ONCE: usize = 30;
/// The frames from one key to the next when they are pressed in turn, and how long each is held.
pub(super) const TURN: usize = 6 * SECOND as usize;
pub(super) const HELD: usize = 5 * SECOND as usize;
/// The most frames of silence after one press.
pub(super) const QUIET: usize = 60 * SECOND as usize;

/// What the hands do on one layout.
pub(super) struct Fingers {
    /// Every slot, in the order the keys are pressed: the largest key first, then across the board.
    order: Vec<usize>,
}

impl Fingers {
    pub(super) fn new(layout: &Layout) -> Self {
        let n = layout.keys.len();
        // A press lights every slot of its key: the space bar counts with all its LEDs.
        let area = |slot: usize| -> f32 {
            let key = layout.keys[slot].id.base();
            layout
                .keys
                .iter()
                .filter(|k| k.id.base() == key)
                .map(|k| k.rect[2] * k.rect[3])
                .sum()
        };
        let largest = (0..n).max_by(|&a, &b| area(a).total_cmp(&area(b)));
        // A prime that does not divide the number of keys reaches every one.
        let stride = [23, 29, 31]
            .into_iter()
            .find(|&s| !n.is_multiple_of(s))
            .unwrap_or(1);
        let across = (0..n).map(|i| (i * stride + 5) % n);
        let order = largest
            .into_iter()
            .chain(across.filter(|&slot| Some(slot) != largest))
            .collect();
        Self { order }
    }

    pub(super) fn order(&self) -> &[usize] {
        &self.order
    }

    /// Frame `f` of a run of `frames`: the name of what is done, what it is, and the strokes.
    pub(super) fn frame(
        &self,
        play: Play,
        f: usize,
        frames: usize,
    ) -> (&'static str, Hands, Strokes) {
        match play {
            Play::Nobody => ("nobody typing", Hands::Off, Vec::new()),
            Play::Press { slot, down } => {
                let strokes = match f {
                    ONCE => vec![(slot, KeyState::Down)],
                    _ if f == ONCE + down => vec![(slot, KeyState::Up)],
                    _ => Vec::new(),
                };
                let name = if down == TAP {
                    "one key pressed once"
                } else {
                    "one key held"
                };
                (name, Hands::OneKey, strokes)
            }
            Play::InTurn => self.in_turn(f, QUIET.min(frames / 6)),
            Play::Typing => self.typing(f),
        }
    }

    /// One press and `quiet` frames of nothing, then each key held in turn: what builds up over presses seconds apart.
    fn in_turn(&self, f: usize, quiet: usize) -> (&'static str, Hands, Strokes) {
        let name = "keys pressed one after another";
        let (slot, at, down) = match f.checked_sub(quiet) {
            None => (self.order[0], f.checked_sub(ONCE), TAP),
            Some(at) => (
                self.order[(at / TURN) % self.order.len()],
                Some(at % TURN),
                HELD,
            ),
        };
        let strokes = match at {
            Some(0) => vec![(slot, KeyState::Down)],
            Some(at) if at == down => vec![(slot, KeyState::Up)],
            _ => Vec::new(),
        };
        (name, Hands::InTurn, strokes)
    }

    fn typing(&self, f: usize) -> (&'static str, Hands, Strokes) {
        let turn = PLAYED + PAUSE;
        let (name, hands, pattern) = PATTERNS[(f / turn) % PATTERNS.len()];
        let at = f % turn;
        let strokes = if at < PLAYED + 5 {
            pattern(at, self.order.len())
        } else {
            Vec::new()
        };
        (name, hands, strokes)
    }
}
