//! Reactive: a pressed key is a star. It swells while held; let go, it falls in on itself and throws out a
//! ragged shell, and a lumpy remnant cools where it stood.

use led_core::{Rgb, dial::supernova};

use super::super::{
    canvas::Canvas,
    noise::noise,
    tone::{gradient, smoothstep},
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba};

/// Seconds at speed 1.0: the fall inward after the release, and all that follows.
const COLLAPSE: f32 = 0.08;
const LIFE: f32 = 2.6;
/// More than this many stars at once drop the oldest.
const MAX_STARS: usize = 12;

pub(crate) struct Supernova {
    colors: Vec<Rgb>,
    speed: f32,
    /// Key units the shell reaches for a lone quick press.
    reach: f32,
    /// How ragged it is and how far a held star swells, of the usual.
    torn: f32,
    swell: f32,
    life: f32,
    stars: Touches,
    canvas: Canvas,
}

impl Supernova {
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
            reach: dials.get(&supernova::REACH),
            torn: dials.part(&supernova::TORN),
            swell: dials.part(&supernova::SWELL),
            life: LIFE * dials.part(&supernova::STAY),
            stars: Touches::new(MAX_STARS),
            canvas: Canvas::new(),
        }
    }
}

impl Effect for Supernova {
    /// The core is the first colour, the shell and the remnant cool toward the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.stars.take(ctx);
        self.stars
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < self.life));
        self.canvas.begin(ctx);
        let hue = |p: f32| gradient::open(&self.colors, p);
        for star in self.stars.iter() {
            let n = star.times(ctx.t, self.speed);
            let swell = 1.0 - (-n.held / 0.9).exp();
            // Seconds since the burst, negative before it.
            let burst = n.gone.map_or(-COLLAPSE, |g| g - COLLAPSE);
            if burst < 0.0 {
                let fall = 1.0 + burst / COLLAPSE;
                let breath = 0.12 * swell * (n.age * 5.0).sin();
                // The first instant is wide, then it draws in; a long hold makes a giant.
                let radius = 1.0 + 1.1 * (-n.age / 0.05).exp() + 2.6 * swell * self.swell + breath;
                let radius = radius + (0.9 - radius) * fall;
                self.canvas.dot(
                    star.pos,
                    radius,
                    0.85,
                    hue(0.5 * swell * (1.0 - fall) + 0.2),
                );
                self.canvas.dot(star.pos, 0.9, 0.9, hue(0.0));
                continue;
            }
            let crowd = star.room * star.room;
            let power = crowd.sqrt().min(0.3 + 0.7 * crowd) * (0.85 + 0.55 * swell);
            let reach = self.reach * power * (1.0 - (-burst / 0.2).exp());
            let shell = (-burst / (0.1 + 0.2 * crowd)).exp();
            let cloud = (1.0 - (-burst / 0.12).exp())
                * (1.0 - burst / (self.life - COLLAPSE) / (0.25 + 0.75 * crowd)).max(0.0);
            let seed = f64::from(star.random(0)) * 100.0;
            let core = (-burst / 0.22).exp();
            // What is not torn is even: all directions fly as far as they do on average.
            let even = 1.0 - self.torn;
            // The torn front lies between these, so only a key near them has to look for it.
            let [near, far] =
                [0.0, 1.0].map(|torn| reach * (0.7 + 0.35 * even + 0.7 * self.torn * torn));
            self.canvas.paint(|[x, y]| {
                let (dx, dy) = (x - star.pos[0], y - star.pos[1]);
                let r = dx.hypot(dy);
                if r > reach * (1.4 + 0.35 * (self.torn - 1.0)) + 1.2 {
                    return None;
                }
                let (cx, cy) = (f64::from(dx / r.max(0.1)), f64::from(dy / r.max(0.1)));
                // Torn: some directions fly further and brighter than others.
                let edge = if r > near - 1.15 && r < far + 1.15 {
                    let torn = noise(cx * 1.6 + seed, cy * 1.6, 0.0);
                    let front = reach * (0.7 + 0.35 * even + 0.7 * self.torn * torn);
                    smoothstep(1.15, 0.0, (r - front).abs())
                        * shell
                        * (0.35 + 0.5 * even + self.torn * torn)
                } else {
                    0.0
                };
                let size = 2.4 * power;
                let dust = if r < size && cloud > 0.0 {
                    let lumps = noise(
                        f64::from(x) * 0.8 + seed,
                        f64::from(y) * 0.8,
                        f64::from(burst) * 0.5,
                    );
                    smoothstep(size, 0.0, r) * smoothstep(0.3, 0.75, lumps) * cloud * cloud
                } else {
                    0.0
                };
                let level = edge.max(dust * 0.75 * crowd);
                let cool = if edge > dust * 0.75 {
                    0.15 + burst / 0.5
                } else {
                    0.45 + 0.55 * burst / 1.2
                };
                Some((level, hue(cool)))
            });
            self.canvas.dot(
                star.pos,
                1.2 + 0.8 * core,
                core,
                hue(0.5 * (1.0 - core) + 0.2),
            );
            // What stays of the star: one small hot point.
            self.canvas
                .dot(star.pos, 0.9, 0.7 * cloud, hue(0.25 * burst));
        }
        self.canvas.show(out);
        self.stars.next(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
