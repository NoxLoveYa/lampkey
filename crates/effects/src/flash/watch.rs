//! The rules of [`crate::flash`] on the frames of one keyboard, one after another.

use led_core::Rgb;

use super::{
    MOST, Rule,
    area::{MOST_UNITS, Sight},
    measure::{GENERAL, HUE, Key, MEASURES, RED, Rises, SECOND, Sample, VALUE},
};

/// A key is compared with what it was these frames before, 100 ms: changes of different keys within that time are one
/// change of the area they cover.
const TOGETHER: usize = SECOND as usize / 10;

/// The boards areas in turns are counted on: at full light, and dimmed as the app dims (every channel scaled), to
/// these brightnesses and to the one of the look itself. A board at full light can hide what a dimmed one shows: keys
/// that darken a little hold the difference of the areas down, until dimmed their change is too small to count.
const STEPS: [f32; 7] = [1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.4];
/// [`STEPS`] and the look's own.
const BOARDS: usize = STEPS.len() + 1;

/// What one key shows on each board.
type Shown = [Sample; BOARDS];
/// A rule broken in one frame.
#[derive(Clone, Copy, Debug)]
pub(super) struct Found {
    pub(super) rule: Rule,
    /// Flashes within the second that ends in this frame.
    pub(super) per_second: u32,
    /// The key units that flash, within the circle of sight.
    pub(super) units: f32,
    /// A key of what flashes.
    pub(super) key: usize,
}

/// One circle of sight as a whole: whether more than may flash at once last got brighter, and how often it did.
#[derive(Clone, Copy, Default)]
struct Circle {
    up: bool,
    rises: Rises,
}

/// What the areas in turns are counted in, reused between frames.
#[derive(Default)]
struct Scratch {
    /// The keys that got brighter or darker.
    changed: Vec<(usize, f32)>,
    /// For each circle: the key units that got brighter less those that got darker, and how much its light grew.
    sums: Vec<f32>,
    gained: Vec<f32>,
}
/// What one WCAG measure has seen of the board.
struct Seen {
    measure: usize,
    rule: Rule,
    in_turns: Rule,
    /// For each key, the frame until which it counts as flashing too often.
    over: Vec<u32>,
    /// For each circle, one for each board: what takes turns is what one of them shows.
    circles: Vec<[Circle; BOARDS]>,
}

pub(super) struct Watch<'a> {
    sight: &'a Sight,
    /// The brightness of each board, the brightest first.
    boards: [f32; BOARDS],
    keys: Vec<Key>,
    seen: [Seen; 3],
    /// The last [`TOGETHER`] frames, a sample for each key.
    past: [Vec<Shown>; TOGETHER],
    /// The last frame: a key that keeps its colour is not worked out again.
    now: Vec<Shown>,
    chosen: Vec<usize>,
    scratch: Scratch,
}

impl<'a> Watch<'a> {
    /// For the board of `keys` keys that `sight` was made of, showing a look at brightness `light`, `0.0..=1.0`.
    pub(super) fn new(sight: &'a Sight, keys: usize, light: f32) -> Self {
        let mut boards = [light; BOARDS];
        boards[1..].copy_from_slice(&STEPS);
        boards.sort_by(|a, b| b.total_cmp(a));
        let seen = [
            (GENERAL, Rule::General, Rule::GeneralInTurns),
            (RED, Rule::Red, Rule::RedInTurns),
            (HUE, Rule::Red, Rule::RedInTurns),
        ]
        .map(|(measure, rule, in_turns)| Seen {
            measure,
            rule,
            in_turns,
            over: vec![0; keys],
            circles: vec![Default::default(); sight.circles()],
        });
        Self {
            sight,
            boards,
            keys: vec![Key::default(); keys],
            seen,
            past: Default::default(),
            now: Vec::new(),
            chosen: Vec::new(),
            scratch: Scratch::default(),
        }
    }

    /// The colours of `frame`, one for each key: a rule it breaks, one that counts an area before the one of a key.
    pub(super) fn frame(&mut self, frame: u32, colors: &[Rgb]) -> Option<Found> {
        let boards = self.boards;
        let shown = |c: Rgb| -> Shown { boards.map(|light| Sample::of(dimmed(c, light))) };
        if self.now.is_empty() {
            self.now.extend(colors.iter().map(|&c| shown(c)));
        }
        for (key, &c) in self.now.iter_mut().zip(colors) {
            // The first board is at full light, so its colour is the key's.
            if key[0].color != c {
                *key = shown(c);
            }
        }
        // Before the first frame the board was as in it.
        if self.past[0].is_empty() {
            self.past = std::array::from_fn(|_| self.now.clone());
        }
        let (mut found, mut one_key) = (None, None);
        // By each measure, the last key that rose too often in this frame.
        let mut too_often = [None; MEASURES];
        for (slot, (key, [sample, ..])) in self.keys.iter_mut().zip(&self.now).enumerate() {
            let rose = key.frame(frame, sample);
            if rose[VALUE] && key.count(VALUE) as usize > MOST {
                one_key.get_or_insert(Found {
                    rule: Rule::Brightness,
                    per_second: key.count(VALUE),
                    units: self.sight.units(slot),
                    key: slot,
                });
            }
            for seen in &mut self.seen {
                if rose[seen.measure] && key.count(seen.measure) as usize > MOST {
                    seen.over[slot] = frame + SECOND;
                    too_often[seen.measure] = Some(slot);
                }
            }
        }
        let before = &mut self.past[frame as usize % TOGETHER];
        for seen in &mut self.seen {
            if let Some(slot) = too_often[seen.measure]
                && found.is_none()
            {
                found = seen.keys_at_once(
                    frame,
                    slot,
                    &self.keys,
                    self.sight,
                    &mut self.chosen,
                    &mut self.scratch.sums,
                );
            }
            // Every change is followed, found or not: the circles keep their count.
            let turns =
                seen.areas_in_turns(frame, (before, &self.now), self.sight, &mut self.scratch);
            found = found.or(turns);
        }
        before.clone_from(&self.now);
        found.or(one_key)
    }
}

/// `c` as the app sends it with the light at `light`, `0.0..=1.0`: every channel scaled and rounded.
fn dimmed(c: Rgb, light: f32) -> Rgb {
    let channel = |v: u8| (f32::from(v) * light).round() as u8;
    Rgb::new(channel(c.r), channel(c.g), channel(c.b))
}

impl Seen {
    /// Keys that each flash too often, within the same second: more of them in one circle than may flash at once.
    fn keys_at_once(
        &self,
        frame: u32,
        slot: usize,
        keys: &[Key],
        sight: &Sight,
        chosen: &mut Vec<usize>,
        sums: &mut Vec<f32>,
    ) -> Option<Found> {
        chosen.clear();
        chosen.extend((0..keys.len()).filter(|&k| self.over[k] > frame));
        if chosen.iter().map(|&k| sight.units(k)).sum::<f32>() <= MOST_UNITS {
            return None;
        }
        sight.within(chosen, sums);
        let units = sums.iter().copied().fold(0.0, f32::max);
        (units > MOST_UNITS).then(|| Found {
            rule: self.rule,
            per_second: keys[slot].count(self.measure),
            units,
            key: slot,
        })
    }

    /// Areas that take turns: in one circle, the keys that got brighter in the last 100 ms, less those that got
    /// darker, cover more than may flash at once, then the other way round, more than [`MOST`] times a second,
    /// whichever keys they are. Light that moves across the board brightens as much as it darkens, and the circle's
    /// own light has to go the same way as its keys: many that gain a little as a few lose much is no flash.
    ///
    /// All of it on each board, each on its own.
    fn areas_in_turns(
        &mut self,
        frame: u32,
        (before, now): (&[Shown], &[Shown]),
        sight: &Sight,
        scratch: &mut Scratch,
    ) -> Option<Found> {
        let measure = self.measure;
        let Scratch {
            changed,
            sums,
            gained,
        } = scratch;
        let mut found: Option<Found> = None;
        for board in 0..BOARDS {
            // A change of hue is the same on a dimmed board, and its light grows by less: full light shows all.
            if board > 0 && measure == HUE {
                break;
            }
            // The keys whose colour changed, each with what this board shows of it now and showed before.
            let moved = || {
                now.iter()
                    .zip(before)
                    .enumerate()
                    .filter(|(_, (now, before))| now[0].color != before[0].color)
                    .map(move |(slot, (now, before))| (slot, &now[board], &before[board]))
            };
            changed.clear();
            let (mut brighter, mut darker) = (0.0, 0.0);
            for (slot, now, before) in moved() {
                let sign = now.change(before, measure);
                if sign != 0.0 {
                    changed.push((slot, sign));
                    *(if sign > 0.0 {
                        &mut brighter
                    } else {
                        &mut darker
                    }) += sight.units(slot);
                }
            }
            // A dimmed board changes no more than a brighter one: nothing is left for those after this.
            if brighter <= MOST_UNITS && darker <= MOST_UNITS {
                break;
            }
            for sums in [&mut *sums, &mut *gained] {
                sums.clear();
                sums.resize(sight.circles(), 0.0);
            }
            for &(slot, sign) in changed.iter() {
                sight.add(slot, sign, sums);
            }
            for (slot, now, before) in moved() {
                sight.add(slot, now.gain(before, measure), gained);
            }
            let least = MOST_UNITS * Sample::swing(measure);
            for (i, circle) in self.circles.iter_mut().enumerate() {
                let circle = &mut circle[board];
                let (units, gain) = (sums[i], gained[i]);
                if circle.up {
                    circle.up = !(units < -MOST_UNITS && gain <= -least);
                    continue;
                }
                if units <= MOST_UNITS || gain < least {
                    continue;
                }
                circle.up = true;
                let per_second = circle.rises.add(frame);
                if per_second as usize <= MOST || found.is_some_and(|f| f.units >= units) {
                    continue;
                }
                let key = changed
                    .iter()
                    .find(|c| c.1 > 0.0 && sight.share(c.0, i) > 0.0)
                    .map_or(0, |c| c.0);
                found = Some(Found {
                    rule: self.in_turns,
                    per_second,
                    units,
                    key,
                });
            }
        }
        found
    }
}
#[cfg(test)]
mod tests;
