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

/// What one WCAG measure has seen of the board.
struct Seen {
    measure: usize,
    rule: Rule,
    in_turns: Rule,
    /// For each key, the frame until which it counts as flashing too often.
    over: Vec<u32>,
    circles: Vec<Circle>,
}

pub(super) struct Watch<'a> {
    sight: &'a Sight,
    keys: Vec<Key>,
    seen: [Seen; 3],
    /// The last [`TOGETHER`] frames, a sample for each key.
    past: [Vec<Sample>; TOGETHER],
    /// Reused between frames.
    now: Vec<Sample>,
    chosen: Vec<usize>,
    sums: Vec<f32>,
}

impl<'a> Watch<'a> {
    /// For the board of `keys` keys that `sight` was made of.
    pub(super) fn new(sight: &'a Sight, keys: usize) -> Self {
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
            circles: vec![Circle::default(); sight.circles()],
        });
        Self {
            sight,
            keys: vec![Key::default(); keys],
            seen,
            past: Default::default(),
            now: Vec::new(),
            chosen: Vec::new(),
            sums: Vec::new(),
        }
    }

    /// The colours of `frame`, one for each key: a rule it breaks, one that counts an area before the one of a key.
    pub(super) fn frame(&mut self, frame: u32, colors: &[Rgb]) -> Option<Found> {
        self.now.clear();
        self.now.extend(colors.iter().map(|&c| Sample::of(c)));
        // Before the first frame the board was as in it.
        if self.past[0].is_empty() {
            self.past = std::array::from_fn(|_| self.now.clone());
        }
        let (mut found, mut one_key) = (None, None);
        // By each measure, the last key that rose too often in this frame.
        let mut too_often = [None; MEASURES];
        for (slot, (key, sample)) in self.keys.iter_mut().zip(&self.now).enumerate() {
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
                    &mut self.sums,
                );
            }
            // Every change is followed, found or not: the circles keep their count.
            let turns = seen.areas_in_turns(frame, (before, &self.now), self.sight, &mut self.sums);
            found = found.or(turns);
        }
        before.clone_from(&self.now);
        found.or(one_key)
    }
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
    fn areas_in_turns(
        &mut self,
        frame: u32,
        (before, now): (&[Sample], &[Sample]),
        sight: &Sight,
        sums: &mut Vec<f32>,
    ) -> Option<Found> {
        let measure = self.measure;
        let changed = || {
            now.iter()
                .zip(before)
                .map(move |(now, before)| now.change(before, measure))
                .enumerate()
                .filter(|c| c.1 != 0.0)
        };
        let (mut up, mut down) = (0.0, 0.0);
        for (slot, sign) in changed() {
            *(if sign > 0.0 { &mut up } else { &mut down }) += sight.units(slot);
        }
        if up <= MOST_UNITS && down <= MOST_UNITS {
            return None;
        }
        sums.clear();
        sums.resize(sight.circles(), 0.0);
        for (slot, sign) in changed() {
            sight.add(slot, sign, sums);
        }
        let least = Sample::least_gain(MOST_UNITS, measure);
        let gained = |circle: usize| -> f32 {
            now.iter()
                .zip(before)
                .enumerate()
                .map(|(k, (now, before))| (now.gain(before, measure), k))
                .filter(|g| g.0 != 0.0)
                .map(|(gain, k)| gain * sight.share(k, circle))
                .sum()
        };
        let mut found: Option<Found> = None;
        for (i, (circle, &units)) in self.circles.iter_mut().zip(sums.iter()).enumerate() {
            if circle.up {
                circle.up = !(units < -MOST_UNITS && gained(i) <= -least);
                continue;
            }
            if units <= MOST_UNITS || gained(i) < least {
                continue;
            }
            circle.up = true;
            let per_second = circle.rises.add(frame);
            if per_second as usize <= MOST || found.is_some_and(|f| f.units >= units) {
                continue;
            }
            let key = changed()
                .find(|c| c.1 > 0.0 && sight.share(c.0, i) > 0.0)
                .map_or(0, |c| c.0);
            found = Some(Found {
                rule: self.in_turns,
                per_second,
                units,
                key,
            });
        }
        found
    }
}
#[cfg(test)]
mod tests;
