//! Reactive: a blob of goo sits on the key you press. The next key pulls it over: a thread stretches between
//! the two, lumps slide along it, it sags, thins and snaps, and both ends whip back into their blobs.

use led_core::{KeyState, Rgb, dial::sticky_goo};

use super::{
    super::lights::to_segment,
    super::space::{distance, events, mix, positions},
    super::touches::make_room,
    glow::{Glow, cover, seconds},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Radius of a blob in key units: `BLOB_MIN` when nearly empty, `BLOB_MIN + BLOB` at a mass of 1.
const BLOB_MIN: f32 = 0.35;
const BLOB: f32 = 0.85;
/// The mass of a fresh blob, of one at rest, and of one under a held key.
const FRESH: f32 = 0.5;
const FULL: f32 = 1.0;
const SWOLLEN: f32 = 1.9;
/// Seconds the last blob sits before it melts, and mass lost per second then; a left one loses `DRAINED`.
const SIT: f32 = 0.9;
const MELT: f32 = 0.4;
const DRAINED: f32 = 1.1;
/// Half the width of a thread at its thinnest place, key units: at the start, and where it snaps.
const THREAD: f32 = 0.54;
const SNAP: f32 = 0.17;
/// How fast a thread thins, per second: always, per key unit of length, per newer thread.
const THIN: f32 = 1.05;
const THIN_LONG: f32 = 0.09;
const THIN_CROWD: f32 = 1.5;
/// Seconds the broken ends take back to their blobs, and the mass the old blob loses with the snap.
const RECOIL: f32 = 0.34;
const TORN: f32 = 0.3;
/// Straight pieces a sagging thread is drawn with.
const PIECES: usize = 8;
const MAX_BLOBS: usize = 8;
const MAX_THREADS: usize = 7;

/// The goo itself, from the settings: shares of the usual.
#[derive(Clone, Copy)]
struct Goo {
    size: f32,
    thread: f32,
    snap: f32,
    /// Seconds.
    sit: f32,
}

struct Blob {
    pos: [f32; 2],
    held: bool,
    mass: f32,
    /// Seconds since the last press or release here.
    idle: f32,
    /// Shivers after a hit: strength, and the phase.
    shiver: f32,
    phase: f32,
}

struct Thread {
    from: [f32; 2],
    to: [f32; 2],
    age: f32,
    /// Half its width in the middle.
    neck: f32,
    /// Seconds since it broke.
    broken: Option<f32>,
    /// Its `points` in this frame.
    line: [[f32; 2]; PIECES + 1],
}

impl Blob {
    fn advance(&mut self, dt: f32, sit: f32, newest: bool) {
        self.idle += dt;
        self.phase += dt * 17.0;
        self.shiver *= (-3.2 * dt).exp();
        if self.held {
            self.mass += (SWOLLEN - self.mass) * (1.0 - (-1.1 * dt).exp());
        } else if !newest {
            self.mass -= DRAINED * dt;
        } else if self.idle < sit {
            self.mass += (FULL - self.mass) * (1.0 - (-7.0 * dt).exp());
        } else {
            self.mass -= MELT * dt;
        }
    }

    /// Light and place in the colour list at `pos`.
    fn light(&self, goo: Goo, pos: [f32; 2]) -> (f32, f32) {
        let wide = 1.0 + self.shiver * 0.35 * self.phase.sin();
        // It droops as it melts.
        let droop = (FULL - self.mass).clamp(0.0, 1.0) * 0.35 * (self.idle / goo.sit).min(1.0);
        let radius = (BLOB_MIN + BLOB * self.mass.max(0.0).sqrt()) * goo.size;
        let d = ((pos[0] - self.pos[0]) / wide).hypot((pos[1] - self.pos[1] - droop) * wide);
        let thin = (self.mass * 4.0).clamp(0.0, 1.0);
        (cover(radius - d) * thin, d / radius * 0.55)
    }
}

impl Thread {
    /// Half its width, `along` 0 at the old key and 1 at the new one: a neck between two flared ends, and
    /// two lumps that slide toward the new key.
    fn half_width(&self, along: f32) -> f32 {
        let flare = (2.0 * along - 1.0).abs().powi(4) * 0.5;
        let lump = |start: f32| {
            let at = (start + self.age * 1.1) % 1.0;
            let len = distance(self.from, self.to);
            (1.0 - ((along - at) * len / 0.9).powi(2)).max(0.0) * 0.3
        };
        self.neck + flare + (lump(0.1) + lump(0.6)) * (along * (1.0 - along) * 6.0).min(1.0)
    }

    /// The part of the thread still there: `(up to, from)` along it. Whole until it breaks.
    fn gap(&self) -> Option<(f32, f32)> {
        let t = (self.broken? / RECOIL).min(1.0);
        // Fast at first, like rubber let go.
        let back = 0.08 + 0.92 * (1.0 - (1.0 - t).powi(2));
        Some((0.5 - 0.5 * back, 0.5 + 0.5 * back))
    }

    /// The thread as a line of points, sagging and still swinging from the pull. `wide`: its width, of the usual.
    fn points(&self, wide: f32, floor: f32) -> [[f32; 2]; PIECES + 1] {
        let len = distance(self.from, self.to);
        let slack = 1.0 - (self.neck / (THREAD * wide)).min(1.0);
        let swing = 0.35 * (-3.0 * self.age).exp() * (self.age * 15.0).sin();
        let sag = (0.2 + 0.13 * len).min(1.15) * slack + swing;
        std::array::from_fn(|i| {
            let along = i as f32 / PIECES as f32;
            let [x, y] = mix(self.from, self.to, along);
            // Never below the last row.
            [x, (y + sag * 4.0 * along * (1.0 - along)).min(floor.max(y))]
        })
    }

    /// Light and place in the colour list at `pos`, given its `points`.
    fn light(&self, pos: [f32; 2], points: &[[f32; 2]; PIECES + 1]) -> (f32, f32) {
        let mut near = (f32::MAX, 0.0);
        for (i, ends) in points.windows(2).enumerate() {
            let (d, along) = to_segment(pos, ends[0], ends[1]);
            if d < near.0 {
                near = (d, (i as f32 + along) / PIECES as f32);
            }
        }
        let (mut d, mut along) = near;
        let mut half = self.half_width(along);
        let mut tip = 0.0;
        if let Some((left, right)) = self.gap()
            && (left..right).contains(&along)
        {
            // In the gap: what reaches here is the round drop on the nearer broken end.
            along = if along - left < right - along {
                left
            } else {
                right
            };
            let at = along * PIECES as f32;
            let i = (at as usize).min(PIECES - 1);
            d = distance(pos, mix(points[i], points[i + 1], at - i as f32));
            half = 0.8;
            tip = 0.35;
        }
        // Thinner than a key: it dims instead.
        let strength = (half / 0.42).min(1.0);
        (
            cover(half.max(0.4) - d) * strength,
            (1.05 - half * 0.8 - tip).max(0.0),
        )
    }
}

pub(crate) struct StickyGoo {
    colors: Vec<Rgb>,
    speed: f32,
    goo: Goo,
    /// Oldest first: the last one is where the goo sits now.
    blobs: Vec<Blob>,
    threads: Vec<Thread>,
}

impl StickyGoo {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        Self {
            colors,
            speed,
            goo: Goo {
                size: dials.part(&sticky_goo::SIZE),
                thread: dials.part(&sticky_goo::THREAD),
                snap: dials.part(&sticky_goo::SNAP),
                sit: SIT * dials.part(&sticky_goo::STAY),
            },
            blobs: Vec::with_capacity(MAX_BLOBS),
            threads: Vec::with_capacity(MAX_THREADS),
        }
    }

    fn advance(&mut self, dt: f32) {
        let last = self.blobs.len().saturating_sub(1);
        for (i, blob) in self.blobs.iter_mut().enumerate() {
            blob.advance(dt, self.goo.sit, i == last);
        }
        let threads = self.threads.len();
        for (i, thread) in self.threads.iter_mut().enumerate() {
            thread.age += dt;
            if let Some(broken) = &mut thread.broken {
                *broken += dt;
                continue;
            }
            let len = distance(thread.from, thread.to);
            let newer = (threads - 1 - i) as f32;
            let thin = (THIN + THIN_LONG * len + THIN_CROWD * newer) / self.goo.snap;
            thread.neck *= (-thin * dt).exp();
            // A wide thread snaps while it is wider, so the width does not change when.
            if thread.neck < SNAP * self.goo.thread {
                thread.broken = Some(0.0);
                // The ends hit their blobs.
                for blob in &mut self.blobs {
                    if blob.pos == thread.from || blob.pos == thread.to {
                        blob.shiver = 0.9;
                        blob.phase = 0.0;
                    }
                    if blob.pos == thread.from && !blob.held {
                        blob.mass = (blob.mass - TORN).max(0.08);
                    }
                }
            }
        }
        self.threads
            .retain(|t| t.broken.is_none_or(|since| since < RECOIL));
        self.blobs.retain(|b| b.mass > 0.0);
    }

    fn press(&mut self, pos: [f32; 2]) {
        if let Some(from) = self.blobs.last().filter(|b| b.pos != pos) {
            if self.threads.len() >= MAX_THREADS {
                self.threads.remove(0);
            }
            // Pulled again at once there is little goo to pull: fast typing spins fine threads.
            let busy = self.threads.iter().filter(|t| t.age < 0.25).count();
            self.threads.push(Thread {
                from: from.pos,
                to: pos,
                age: 0.0,
                neck: THREAD * self.goo.thread / (1.0 + 0.3 * busy as f32),
                broken: None,
                line: [from.pos; PIECES + 1],
            });
        }
        // Goo already on this key stays part of the new blob.
        let mut mass = FRESH;
        if let Some(i) = self.blobs.iter().position(|b| b.pos == pos) {
            mass = self.blobs.remove(i).mass.max(FRESH);
        } else {
            make_room(&mut self.blobs, MAX_BLOBS, |b| b.held);
        }
        self.blobs.push(Blob {
            pos,
            held: true,
            mass,
            idle: 0.0,
            shiver: 0.8,
            phase: 0.0,
        });
    }
}

impl Effect for StickyGoo {
    /// Thick goo shows the first colour, a thin thread the last. `Next`: `At` while there is goo, then
    /// `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.advance(seconds(ctx, self.speed));
        for (ev, pos) in events(ctx) {
            match ev.state {
                KeyState::Down => self.press(pos),
                KeyState::Up => {
                    for blob in self.blobs.iter_mut().filter(|b| b.pos == pos) {
                        blob.held = false;
                        blob.idle = 0.0;
                    }
                }
            }
        }
        let floor = ctx.size[1] - 0.5;
        for thread in &mut self.threads {
            thread.line = thread.points(self.goo.thread, floor);
        }
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut glow = Glow::default();
            for blob in &self.blobs {
                let (level, at) = blob.light(self.goo, pos);
                glow.add(level, at);
            }
            for thread in &self.threads {
                let (level, at) = thread.light(pos, &thread.line);
                glow.add(level, at);
            }
            glow.put(&self.colors, px);
        }
        if self.blobs.is_empty() && self.threads.is_empty() {
            Next::OnInput
        } else {
            next_frame(ctx.t)
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}
