//! Plays a stack as the engine does, at 60 frames a second, with nobody typing, with one key on a board at rest and
//! with typing, and holds what reaches the keys to the rules of [`crate::flash`].

use std::{
    fmt,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use led_core::{KeyEvent, KeyId, Layer, Layout, Rgb};

use super::{
    Rule,
    area::Sight,
    hands::{Fingers, HELD, Hands, ONCE, Play, QUIET, TAP, TURN},
    measure::{SECOND, linear},
    watch::Watch,
};
use crate::{Compositor, KeyGrid, Next};

/// One 60 fps frame.
const FRAME: Duration = Duration::from_micros(16_667);
/// Frames played on after a rule is broken, to find how often and how much of it.
const LOOK_ON: usize = 5 * SECOND as usize;
/// Frames without a reaction after which a board a key was pressed on is at rest again.
const SETTLED: usize = 3 * SECOND as usize;
/// A key unit of 19.05 mm, squared, in cm².
const UNIT_CM2: f32 = 1.905 * 1.905;

/// How long, and from when on the engine's clock, a stack is played.
#[derive(Clone, Copy, Debug)]
pub struct Scope {
    /// Seconds with nobody typing, from the start of the clock. A stack that says it stands still stops sooner.
    pub idle: u32,
    /// For a stack that answers keys: seconds with keys pressed in turn, and again with typing; the most seconds a
    /// single press is followed for. 0 plays no keys but `alone`.
    pub typing: u32,
    /// With `typing` 0: the keys that are each pressed once and held, on a board at rest. With typing it is all.
    pub alone: &'static [KeyId],
    /// Also this many seconds from each of these later times on the clock (seconds): where layers that run at their
    /// own speeds have drifted apart.
    pub later: (&'static [u64], u32),
    /// The brightness of the look, `0.0..=1.0`, which the app dims the board to: one more board to count on.
    pub light: f32,
}

impl Scope {
    /// What a shared preset is held to. The slowest lap a preset can set is about 11 minutes: 16 colours of a colour
    /// cycle, each rested on for 30 s, at speed 0.1, or 16 breaths at speed 0.1 with both rests (`dial`,
    /// `MIN_SPEED`, `MAX_COLORS`), so 12 minutes hold one lap of every effect.
    pub const SHARED: Self = Self {
        idle: 720,
        typing: 720,
        alone: &[],
        later: (&[3_600, 86_400, 604_800], 60),
        light: 1.0,
    };
}

/// A rule broken, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Flash {
    pub layout: String,
    /// What was being done: the name of it, and what it is.
    pub doing: &'static str,
    pub hands: Hands,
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
    /// How many keys of one unit flash at once, about.
    pub fn keys(&self) -> u32 {
        (self.cm2 / UNIT_CM2).round().max(1.0) as u32
    }

    /// Whether this is worse than `other`: WCAG's counts by area before one key, and either before a jump, of which
    /// no rate is known; then by how often times how much.
    fn worse_than(&self, other: &Flash) -> bool {
        let rank = |f: &Flash| match f.rule {
            Rule::Jump => 0,
            Rule::Brightness => 1,
            _ => 2,
        };
        let amount = |f: &Flash| f.per_second as f32 * f.cm2;
        rank(self)
            .cmp(&rank(other))
            .then(amount(self).total_cmp(&amount(other)))
            .is_gt()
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
            ..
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
    /// It flashes with no typing: with nobody there, or from one key pressed or held on a board at rest.
    Flashes(Flash),
    /// It flashes only while someone types, also seconds between two keys. The worst found, on any stage.
    WhileTyping(Flash),
    /// It could not be played to the end in the time given, so nothing is known.
    TooLong,
}

/// Whether anything flashes too often under `stages`: the layers (top first, as a profile) as each layout shows them.
/// Stages that look alike are played once, on as many threads as there are cores, for at most `limit`.
///
/// Every stage is first played with nobody typing and with one key at a time, each on a board at rest; a failure there
/// is that of the first stage that fails. Only a stack that passes that on all of them is then typed on.
pub fn check(stages: &[(Layout, Vec<Layer>)], scope: Scope, limit: Duration) -> Verdict {
    let end = Instant::now() + limit;
    judge(stages, scope, &|| Instant::now() >= end)
}

/// [`check`], with `late` saying whether the time is up.
fn judge(stages: &[(Layout, Vec<Layer>)], scope: Scope, late: Late) -> Verdict {
    let mut played: Vec<&(Layout, Vec<Layer>)> = Vec::new();
    for stage in stages {
        if !played.iter().any(|done| alike(done, stage)) {
            played.push(stage);
        }
    }
    match over_stages(&played, Part::Calm, scope, late) {
        (Some(flash), _) => return Verdict::Flashes(flash),
        (None, true) => return Verdict::TooLong,
        (None, false) => {}
    }
    match over_stages(&played, Part::Typing, scope, late) {
        (_, true) => Verdict::TooLong,
        (Some(flash), false) => Verdict::WhileTyping(flash),
        (None, false) => Verdict::Passes,
    }
}

/// Whether the time is up.
type Late<'a> = &'a (dyn Fn() -> bool + Sync);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Nobody typing, and one press or one held key on a board at rest: a flash refuses, so the first is enough.
    Calm,
    /// Typing, also slow: every stage is played to the end, for the worst.
    Typing,
}

/// One part on every stage: what was found, and whether the time ran out on any.
fn over_stages(
    played: &[&(Layout, Vec<Layer>)],
    part: Part,
    scope: Scope,
    late: Late,
) -> (Option<Flash>, bool) {
    let next = AtomicUsize::new(0);
    let out_of_time = AtomicBool::new(false);
    let found: Mutex<Vec<(usize, Flash)>> = Mutex::new(Vec::new());
    thread::scope(|threads| {
        for _ in 0..thread::available_parallelism().map_or(4, |n| n.get()) {
            threads.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let beaten =
                        part == Part::Calm && found.lock().unwrap().iter().any(|f| f.0 < at);
                    let Some((layout, layers)) = played.get(at).map(|s| (&s.0, &s.1)) else {
                        break;
                    };
                    if beaten {
                        break;
                    }
                    match stage(layers, layout, part, scope, late) {
                        Ok(None) => {}
                        Ok(Some(flash)) => found.lock().unwrap().push((at, flash)),
                        Err(TimeUp) => out_of_time.store(true, Ordering::Relaxed),
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap();
    found.sort_by_key(|f| f.0);
    let found = found.into_iter().map(|f| f.1).reduce(|first, then| {
        if part == Part::Typing && then.worse_than(&first) {
            then
        } else {
            first
        }
    });
    (found, out_of_time.into_inner())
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

struct TimeUp;

fn stage(
    layers: &[Layer],
    layout: &Layout,
    part: Part,
    scope: Scope,
    late: Late,
) -> Result<Option<Flash>, TimeUp> {
    if layout.keys.is_empty() {
        return Ok(None);
    }
    let keys = scope.typing > 0 || !scope.alone.is_empty();
    let reads = keys && Compositor::new(layers).needs_input();
    let (starts, seconds) = scope.later;
    let frames = |seconds: u32| seconds as usize * SECOND as usize;
    let sight = Sight::new(layout);
    let fingers = Fingers::new(layout);
    // Each run: when it starts on the clock (seconds), the most frames of it, and the hands.
    let mut runs: Vec<(u64, usize, Play)> = Vec::new();
    let through = |runs: &mut Vec<(u64, usize, Play)>, typing: u32, play| {
        runs.push((0, frames(typing), play));
        runs.extend(starts.iter().map(|&from| (from, frames(seconds), play)));
    };
    match part {
        Part::Calm => {
            through(&mut runs, scope.idle, Play::Nobody);
            if reads {
                let (quiet, pressed) = if scope.typing > 0 {
                    (QUIET.min(frames(scope.typing)), fingers.order().to_vec())
                } else {
                    let slot = |&key: &KeyId| layout.slots(key).next();
                    (QUIET, scope.alone.iter().filter_map(slot).collect())
                };
                // A press of each key on a board of its own, each at another moment of the clock. With typing the
                // first key is also held for as long as a press is followed: what takes that long to start.
                let mut press = |from: u64, turn: usize, slot| {
                    let from = from + (turn * TURN) as u64 / u64::from(SECOND);
                    let long = if turn == 0 && scope.typing > 0 {
                        quiet.max(HELD)
                    } else {
                        HELD
                    };
                    for down in [TAP, long] {
                        runs.push((from, ONCE + down + quiet, Play::Press { slot, down }));
                    }
                };
                for (turn, &slot) in pressed.iter().enumerate() {
                    press(0, turn, slot);
                }
                for &from in starts {
                    let some = pressed.iter().take(frames(seconds) / TURN);
                    for (turn, &slot) in some.enumerate() {
                        press(from, turn, slot);
                    }
                }
            }
        }
        Part::Typing if reads && scope.typing > 0 => {
            through(&mut runs, scope.typing, Play::InTurn);
            through(&mut runs, scope.typing, Play::Typing);
        }
        Part::Typing => {}
    }
    let mut worst: Option<Flash> = None;
    for one in runs {
        if let Some(flash) = run((layers, layout, &sight, &fingers, scope.light), one, late)? {
            if part == Part::Calm {
                return Ok(Some(flash));
            }
            if worst.as_ref().is_none_or(|w| flash.worse_than(w)) {
                worst = Some(flash);
            }
        }
    }
    Ok(worst)
}

/// One run: at most `frames` from `from` seconds on the engine's clock. With nobody or one press, the first rule
/// broken and how bad it gets in the seconds after; with typing, the worst of the whole run.
fn run(
    (layers, layout, sight, fingers, light): (&[Layer], &Layout, &Sight, &Fingers, f32),
    (from, frames, play): (u64, usize, Play),
    late: Late,
) -> Result<Option<Flash>, TimeUp> {
    let typing = matches!(play, Play::InTurn | Play::Typing);
    let mut compositor = Compositor::new(layers);
    let grid = KeyGrid::from_layout(layout);
    let mut watch = Watch::new(sight, grid.len(), light);
    // The mean light of the last 7 frames.
    let mut means = [0.0f32; 7];
    let mut t = Duration::from_secs(from);
    let mut first: Option<Flash> = None;
    let mut last = frames;
    let mut frame = 0;
    // Frames without a reaction since the key of a single press went up.
    let mut settled = 0;
    while frame < last {
        if frame % SECOND as usize == 0 && late() {
            // What was found so far refuses; as the worst of typing it would only warn, of a preset not checked.
            return match first {
                Some(first) if !typing => Ok(Some(first)),
                _ => Err(TimeUp),
            };
        }
        let dt = if frame == 0 { Duration::ZERO } else { FRAME };
        t += dt;
        let (doing, hands, strokes) = fingers.frame(play, frame, frames);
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
            hands,
            at: t.as_secs_f32(),
            key: key.map(|i| layout.keys[i].id.to_string()),
            rule,
            per_second,
            cm2: units * UNIT_CM2,
        };
        let found = watch.frame(frame as u32, &out);
        let found = found.map(|f| flash(Some(f.key), f.rule, f.per_second, f.units));
        let mean = out.iter().map(|&c| luminance(c)).sum::<f32>() / out.len() as f32;
        means.rotate_left(1);
        means[6] = mean;
        // A palm lights the whole board once, as it must.
        let found = found.or_else(|| {
            (hands != Hands::Palm && frame > 5 && mean - means[0] >= 0.5)
                .then(|| flash(None, Rule::Jump, 0, 0.0))
        });
        if let Some(found) = found {
            match &mut first {
                None => {
                    first = Some(found);
                    if !typing {
                        last = last.min(frame + LOOK_ON);
                    }
                }
                Some(first) if typing => {
                    if found.worse_than(first) {
                        *first = found;
                    }
                }
                Some(first) if found.rule == first.rule => {
                    first.per_second = first.per_second.max(found.per_second);
                    first.cm2 = first.cm2.max(found.cm2);
                }
                // A jump of the whole board says nothing of how often: what is then found to flash says more.
                Some(first) if first.rule == Rule::Jump => *first = found,
                Some(_) => {}
            }
        }
        // Nothing changes until the effect does, or until a key: there is nothing more to see.
        if play == Play::Nobody && matches!(next, Next::Static | Next::OnInput) && frame > 2 {
            break;
        }
        // One press: over once the key is up and nothing answers it any more.
        if let Play::Press { down, .. } = play
            && frame > ONCE + down
        {
            let answering = compositor.reactive_animating();
            settled = if answering { 0 } else { settled + 1 };
            if settled >= SETTLED || matches!(next, Next::Static | Next::OnInput) {
                break;
            }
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
