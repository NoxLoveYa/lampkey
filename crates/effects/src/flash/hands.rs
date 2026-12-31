//! What the hands do while a stack is played: nothing, one key at a time, or typing.

use led_core::{KeyState, Layout};

use super::measure::SECOND;

/// What the hands were doing when a flash was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hands {
    /// Nobody typing.
    Off,
    /// One key at a time: pressed once, or held, with seconds between two.
    OneKey,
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
    OneKey,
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
    for (back, state) in [(0, KeyState::Down), (4, KeyState::Up)] {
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

/// One key at a time: the frame of the single press, and the most frames of silence after it.
const ONCE: usize = 30;
const QUIET: usize = 60 * SECOND as usize;
/// Then each key in turn: the frames from one to the next, and how long each is held.
const TURN: usize = 6 * SECOND as usize;
const HELD: usize = 5 * SECOND as usize;

/// What the hands do on one layout.
pub(super) struct Fingers {
    /// Every slot, in the order the keys are held one at a time: the largest key first, then across the board.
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

    /// Frame `f` of a run of `frames`: the name of what is done, what it is, and the strokes.
    pub(super) fn frame(
        &self,
        play: Play,
        f: usize,
        frames: usize,
    ) -> (&'static str, Hands, Strokes) {
        match play {
            Play::Nobody => ("nobody typing", Hands::Off, Vec::new()),
            Play::OneKey => self.one_key(f, QUIET.min(frames / 6)),
            Play::Typing => self.typing(f),
        }
    }

    /// One press and `quiet` frames of nothing, to see what it starts; then each key held in turn.
    fn one_key(&self, f: usize, quiet: usize) -> (&'static str, Hands, Strokes) {
        let Some(at) = f.checked_sub(quiet) else {
            let strokes = match f {
                ONCE => vec![(self.order[0], KeyState::Down)],
                _ if f == ONCE + 4 => vec![(self.order[0], KeyState::Up)],
                _ => Vec::new(),
            };
            return ("one key pressed once", Hands::OneKey, strokes);
        };
        let slot = self.order[(at / TURN) % self.order.len()];
        let strokes = match at % TURN {
            0 => vec![(slot, KeyState::Down)],
            HELD => vec![(slot, KeyState::Up)],
            _ => Vec::new(),
        };
        ("keys held one at a time", Hands::OneKey, strokes)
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
