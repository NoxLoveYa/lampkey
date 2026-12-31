//! Plays a stack as the engine does, at 60 frames a second, with nobody typing and with keys going down and up, and
//! holds what reaches the keys to the rules of [`crate::flash`].

use std::{
    fmt,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use led_core::{KeyEvent, KeyState, Layer, Layout, Rgb};

use super::{
    Rule,
    area::Sight,
    measure::{SECOND, linear},
    watch::Watch,
};
use crate::{Compositor, KeyGrid, Next};

/// One 60 fps frame.
const FRAME: Duration = Duration::from_micros(16_667);
/// Frames played on after a rule is broken, to find how often and how much of it.
const LOOK_ON: usize = 5 * SECOND as usize;
const NOBODY: &str = "nobody typing";
/// A key unit of 19.05 mm, squared, in cm².
const UNIT_CM2: f32 = 1.905 * 1.905;

/// How long, and from when on the engine's clock, a stack is played.
#[derive(Clone, Copy, Debug)]
pub struct Scope {
    /// Seconds with nobody typing, from the start of the clock. A stack that says it stands still stops sooner.
    pub idle: u32,
    /// Seconds with typing, for a stack that answers it. At 0 nobody types in [`later`](Self::later) either.
    pub typing: u32,
    /// Also this many seconds from each of these later times on the clock (seconds): where layers that run at their
    /// own speeds have drifted apart.
    pub later: (&'static [u64], u32),
}

impl Scope {
    /// What a shared preset is held to. The slowest lap a preset can set is about 11 minutes: 16 colours of a colour
    /// cycle, each rested on for 30 s, at speed 0.1, or 16 breaths at speed 0.1 with both rests (`dial`,
    /// `MIN_SPEED`, `MAX_COLORS`), so 12 minutes hold one lap of every effect.
    pub const SHARED: Self = Self {
        idle: 720,
        typing: 720,
        later: (&[3_600, 86_400, 604_800], 60),
    };
}

/// Why a stack failed.
#[derive(Clone, Debug, PartialEq)]
pub struct Flash {
    pub layout: String,
    /// What was being done: nobody typing, or the typing pattern.
    pub doing: &'static str,
    /// Seconds on the engine's clock.
    pub at: f32,
    /// A key of what flashes, or `None` for the board as a whole.
    pub key: Option<String>,
    pub rule: Rule,
    /// The most flashes within a second in the seconds after it was found; 0 for [`Rule::Jump`].
    pub per_second: u32,
    /// The most that flashes at once within one circle of sight, in cm²; the key's own for [`Rule::Brightness`], 0
    /// for [`Rule::Jump`].
    pub cm2: f32,
}

impl Flash {
    pub fn typing(&self) -> bool {
        self.doing != NOBODY
    }
}

impl fmt::Display for Flash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Flash {
            layout,
            doing,
            at,
            key,
            rule,
            per_second,
            cm2,
        } = self;
        let key = key.as_deref().unwrap_or("the board");
        write!(
            f,
            "{rule:?} at {key}: {per_second} a second over {cm2:.0} cm², {doing}, on {layout}, {at:.1} s in"
        )
    }
}

/// What [`check`] found.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Passes,
    Flashes(Flash),
    /// It could not be played to the end in the time given, so nothing is known.
    TooLong,
}

/// Whether anything flashes too often under `stages`: the layers (top first, as a profile) as each layout shows them.
/// Stages that look alike are played once, on as many threads as there are cores, for at most `limit`. The failure
/// reported is that of the first stage that fails.
pub fn check(stages: &[(Layout, Vec<Layer>)], scope: Scope, limit: Duration) -> Verdict {
    let mut played: Vec<&(Layout, Vec<Layer>)> = Vec::new();
    for stage in stages {
        if !played.iter().any(|done| alike(done, stage)) {
            played.push(stage);
        }
    }
    let end = Instant::now() + limit;
    let next = AtomicUsize::new(0);
    let late = AtomicBool::new(false);
    let first: Mutex<Option<(usize, Flash)>> = Mutex::new(None);
    thread::scope(|threads| {
        for _ in 0..thread::available_parallelism().map_or(4, |n| n.get()) {
            threads.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let beaten = first.lock().unwrap().as_ref().is_some_and(|f| f.0 < at);
                    let Some((layout, layers)) = played.get(at).map(|s| (&s.0, &s.1)) else {
                        break;
                    };
                    if beaten {
                        break;
                    }
                    match stage(layers, layout, scope, end) {
                        Ok(None) => {}
                        Ok(Some(flash)) => {
                            let mut first = first.lock().unwrap();
                            if first.as_ref().is_none_or(|f| at < f.0) {
                                *first = Some((at, flash));
                            }
                        }
                        Err(Late) => late.store(true, Ordering::Relaxed),
                    }
                }
            });
        }
    });
    match first.into_inner().unwrap() {
        Some((_, flash)) => Verdict::Flashes(flash),
        None if late.into_inner() => Verdict::TooLong,
        None => Verdict::Passes,
    }
}

/// The same keys in the same places under the same layers: what comes out is the same.
fn alike(a: &(Layout, Vec<Layer>), b: &(Layout, Vec<Layer>)) -> bool {
    let shape = |l: &Layout| {
        (
            l.size,
            l.keys.iter().map(|k| (k.id, k.rect)).collect::<Vec<_>>(),
        )
    };
    a.1 == b.1 && shape(&a.0) == shape(&b.0)
}

struct Late;

fn stage(
    layers: &[Layer],
    layout: &Layout,
    scope: Scope,
    end: Instant,
) -> Result<Option<Flash>, Late> {
    if layout.keys.is_empty() {
        return Ok(None);
    }
    let reads = scope.typing > 0 && Compositor::new(layers).needs_input();
    let mut runs: Vec<(u64, u32, bool)> = vec![(0, scope.idle, false)];
    if reads {
        runs.push((0, scope.typing, true));
    }
    let (starts, seconds) = scope.later;
    runs.extend(starts.iter().map(|&from| (from, seconds, reads)));
    let sight = Sight::new(layout);
    for (from, seconds, typing) in runs {
        if let Some(flash) = run((layers, layout, &sight), (from, seconds, typing), end)? {
            return Ok(Some(flash));
        }
    }
    Ok(None)
}

/// What the hands do on a board of `keys` keys: each pattern in turn, a pause after each.
struct Typing {
    keys: usize,
}

/// A typing pattern: its name, and the slots that go down or up in frame `f` of it.
type Pattern = (&'static str, fn(usize, usize) -> Vec<(usize, KeyState)>);

/// `count` presses, `per_second`, the key up again after 4 frames.
fn taps(f: usize, per_second: f32, slot: impl Fn(usize) -> usize) -> Vec<(usize, KeyState)> {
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

/// Eight keys within 100 ms are a palm: the whole board lights once, as it must.
const PALM: &str = "eight keys held";

/// Fast typing: ten presses a second, each key at most three times in one.
const PATTERNS: [Pattern; 6] = [
    ("typing along a row", |f, n| {
        taps(f, 10.0, |i| (15 + i % 10) % n)
    }),
    ("typing everywhere", |f, n| {
        taps(f, 10.0, |i| (i * 23 + 5) % n)
    }),
    ("typing on four keys", |f, n| {
        taps(f, 10.0, |i| (30 + i % 4) % n)
    }),
    ("one key tapped", |f, n| taps(f, 3.0, |_| 30 % n)),
    ("one key held", |f, n| {
        if f == 1 {
            vec![(32 % n, KeyState::Down)]
        } else if f == 240 {
            vec![(32 % n, KeyState::Up)]
        } else {
            Vec::new()
        }
    }),
    (PALM, |f, n| match f {
        1..=8 => vec![((10 + (f - 1) * 6) % n, KeyState::Down)],
        200..=207 => vec![((10 + (f - 200) * 6) % n, KeyState::Up)],
        _ => Vec::new(),
    }),
];

/// Frames of a pattern, and of the pause after it.
const PLAYED: usize = 240;
const PAUSE: usize = 180;

impl Typing {
    fn frame(&self, f: usize) -> (&'static str, Vec<(usize, KeyState)>) {
        let turn = PLAYED + PAUSE;
        let (name, pattern) = PATTERNS[(f / turn) % PATTERNS.len()];
        let at = f % turn;
        let strokes = if at < PLAYED + 5 {
            pattern(at, self.keys)
        } else {
            Vec::new()
        };
        (name, strokes)
    }
}

/// One run: `seconds` from `from` on the engine's clock.
fn run(
    (layers, layout, sight): (&[Layer], &Layout, &Sight),
    (from, seconds, typing): (u64, u32, bool),
    end: Instant,
) -> Result<Option<Flash>, Late> {
    let mut compositor = Compositor::new(layers);
    let grid = KeyGrid::from_layout(layout);
    let mut watch = Watch::new(sight, grid.len());
    let hands = Typing { keys: grid.len() };
    // The mean light of the last 7 frames.
    let mut means = [0.0f32; 7];
    let mut t = Duration::from_secs(from);
    let mut first: Option<Flash> = None;
    let mut last = seconds as usize * SECOND as usize;
    let mut frame = 0;
    while frame < last {
        if frame % SECOND as usize == 0 && Instant::now() >= end {
            return if first.is_some() {
                Ok(first)
            } else {
                Err(Late)
            };
        }
        let dt = if frame == 0 { Duration::ZERO } else { FRAME };
        t += dt;
        let (doing, strokes) = match typing {
            true => hands.frame(frame),
            false => (NOBODY, Vec::new()),
        };
        let input: Vec<KeyEvent> = strokes
            .iter()
            .map(|&(slot, state)| KeyEvent {
                key: layout.keys[slot].id,
                state,
                t,
            })
            .collect();
        let (out, next) = compositor.render(&grid.ctx(t, dt, &input));
        let flash = |key: Option<usize>, rule, per_second, units: f32| Flash {
            layout: layout.id.clone(),
            doing,
            at: t.as_secs_f32(),
            key: key.map(|i| layout.keys[i].id.to_string()),
            rule,
            per_second,
            cm2: units * UNIT_CM2,
        };
        let found = watch.frame(frame as u32, &out);
        let mean = out.iter().map(|&c| luminance(c)).sum::<f32>() / out.len() as f32;
        means.rotate_left(1);
        means[6] = mean;
        match (&mut first, found) {
            (None, Some(f)) => {
                first = Some(flash(Some(f.key), f.rule, f.per_second, f.units));
                last = last.min(frame + LOOK_ON);
            }
            (Some(first), Some(f)) if f.rule == first.rule => {
                first.per_second = first.per_second.max(f.per_second);
                first.cm2 = first.cm2.max(f.units * UNIT_CM2);
            }
            // A jump of the whole board says nothing of how often: what is then found to flash says more.
            (Some(first), Some(f)) if first.rule == Rule::Jump => {
                *first = flash(Some(f.key), f.rule, f.per_second, f.units);
            }
            (None, None) if doing != PALM && frame > 5 && mean - means[0] >= 0.5 => {
                first = Some(flash(None, Rule::Jump, 0, 0.0));
                last = last.min(frame + LOOK_ON);
            }
            _ => {}
        }
        // Nothing changes until the effect does, or until a key: there is nothing more to see.
        if !typing && matches!(next, Next::Static | Next::OnInput) && frame > 2 {
            break;
        }
        frame += 1;
    }
    Ok(first)
}

fn luminance(c: Rgb) -> f32 {
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

#[cfg(test)]
mod tests;
