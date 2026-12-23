//! A black disc glides over the board and puts out what lies below it. A rim of light burns around it.

use led_core::{Rgb, dial::eclipse};

use super::super::{
    laps::{mix, turn},
    lights::cycle,
    noise::hash,
    space::{positions, time},
    tone::{alpha, dim, gradient, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds from edge to edge, and the part of it that is over when the effect starts.
const CROSSING: f32 = 14.0;
const START: f64 = 0.12;
/// Three rays stand on the rim, reach this many keys beyond it and turn once in so many seconds.
const RAYS: f32 = 3.0;
const RAY: f32 = 2.2;
const RAY_TURN: f64 = 20.0;
/// Real seconds into a wait at which the light of the next disc shows at the edge.
const GLIMMER: f32 = 3.0;

pub(crate) struct Eclipse {
    colors: Vec<Rgb>,
    speed: f32,
    /// Of the disc, in key units.
    radius: f32,
    rim: f32,
    /// Scene seconds.
    crossing: f32,
    /// Real seconds.
    wait: f32,
}

impl Eclipse {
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
            radius: dials.get(&eclipse::SIZE) / 2.0,
            rim: dials.get(&eclipse::RIM),
            crossing: CROSSING * dials.part(&eclipse::CROSSING),
            wait: dials.get(&eclipse::WAIT),
        }
    }

    /// One key, `dx` and `dy` from the middle of the disc. `turned` is where the rays stand, `show` how much of all is
    /// there.
    fn pixel(&self, [dx, dy]: [f32; 2], turned: f32, show: f32) -> Rgba {
        let r = dx.hypot(dy);
        // 1 on the side the disc moves to, 0 behind it.
        let lead = 0.5 + 0.5 * dx / r.max(1e-3);
        let beyond = r - self.radius;
        let disc = smoothstep(0.2, -0.2, beyond);
        let wide = self.rim * (0.6 + 0.6 * lead);
        let burn = (0.5 + 0.5 * lead) * smoothstep(wide + 0.45, wide - 0.25, beyond);
        let ray = (0.5 + 0.5 * (RAYS * (dy.atan2(dx) - turned)).cos()).powi(3);
        let ray = 0.7 * ray * smoothstep(self.rim + RAY, self.rim, beyond);
        let light = burn.max(ray) * (1.0 - disc) * show;
        // The disc is black and there, not clear: with the mix mode Cover it hides what is below.
        let there = 1.0 - (1.0 - disc * show) * (1.0 - light);
        let a = alpha(there);
        if a == 0 {
            return Rgba::CLEAR;
        }
        let at = 1.0 - lead + 0.35 * beyond.max(0.0) / (self.rim + 2.0);
        Rgba::new(dim(gradient::open(&self.colors, at), light / there), a)
    }
}

impl Eclipse {
    /// The light of the next disc at the edge, `waited` real seconds into a wait: a long wait is not a dead board.
    fn glow(&self, waited: f32) -> f32 {
        let near = (waited / self.wait.max(GLIMMER)).clamp(0.0, 1.0);
        mix([0.16, 0.4], near * near) * smoothstep(GLIMMER, GLIMMER + 1.0, waited)
    }
}

/// How high the disc of crossing `n` flies, `0.0..1.0` of the board from the top: above the middle, then below it.
fn height(n: i64) -> f32 {
    let side = if n % 2 == 0 { -1.0 } else { 1.0 };
    0.5 + 0.3 * side * (0.35 + 0.65 * hash(n, 11, 0))
}

impl Effect for Eclipse {
    /// The rim has the first colour in front and the last one behind.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let period = self.crossing + self.wait * self.speed;
        let (n, f) = cycle((t + START * f64::from(self.crossing)) / f64::from(period));
        let at = f * period / self.crossing;
        let crosses = at < 1.0;
        // Between two crossings only the light of the next disc is there. It gives way to the rim that follows it.
        let (glow, cy) = if crosses {
            (
                self.glow(self.wait) * smoothstep(0.05, 0.0, at),
                h * height(n),
            )
        } else {
            let waited = (at - 1.0) * self.crossing / self.speed;
            (self.glow(waited), h * height(n + 1))
        };
        let beside = self.radius + 0.4 * self.rim;
        let cx = mix([-beside, w + beside], at);
        let show = smoothstep(0.0, 0.05, at) * smoothstep(1.0, 0.95, at);
        let turned = turn(t, 1.0 / RAY_TURN);
        let first = gradient::open(&self.colors, 0.0);
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            *px = if crosses {
                self.pixel([x - cx, y - cy], turned, show)
            } else {
                Rgba::CLEAR
            };
            let edge = smoothstep(1.6, 0.4, x) * smoothstep(2.2, 0.8, (y - cy).abs());
            let a = alpha(glow * edge);
            if a > px.a {
                *px = Rgba::new(first, a);
            }
        }
        next_frame(ctx.t)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::{Dials, Direction};

    use super::*;
    use crate::testing::grid;

    /// The light at the edge does not go out before the next disc brings its own.
    #[test]
    fn the_next_disc_enters_without_a_dark_moment() {
        let mut scene = Eclipse::new(Params {
            colors: vec![Rgb::WHITE],
            speed: 1.0,
            direction: Direction::Right,
            dials: Dials::default(),
        });
        let g = grid(5, 15);
        let mut out = vec![Rgba::CLEAR; 5 * 15];
        // It enters after 18.3 seconds.
        for frame in 17 * 60..20 * 60 {
            let now = Duration::from_secs_f64(f64::from(frame) / 60.0);
            scene.render(&g.ctx(now, Duration::ZERO, &[]), &mut out);
            let light = |p: &Rgba| f32::from(p.rgb.r) / 255.0 * f32::from(p.a);
            let most = out.iter().map(light).fold(0.0, f32::max);
            assert!(most > 50.0, "{most} at {now:?}");
        }
    }

    /// The middle of the disc is opaque black, so Cover hides the base there, and the keys far from it are clear.
    #[test]
    fn the_disc_is_black_and_the_rest_is_clear() {
        let mut scene = Eclipse::new(Params {
            colors: vec![Rgb::WHITE],
            speed: 1.0,
            direction: Direction::Right,
            dials: Dials::default(),
        });
        let g = grid(5, 21);
        let mut out = vec![Rgba::CLEAR; 5 * 21];
        // The disc is in the middle of the board.
        let half = Duration::from_secs_f32(CROSSING * (0.5 - START as f32));
        scene.render(&g.ctx(half, Duration::ZERO, &[]), &mut out);
        // The row that crossing `n` flies along.
        let row = |n: i64| (height(n) * 5.0) as usize;
        let along = &out[row(0) * 21..][..21];
        assert_eq!(along[10], Rgba::opaque(Rgb::BLACK));
        assert_eq!((along[0], along[20]), (Rgba::CLEAR, Rgba::CLEAR));
        assert_ne!(row(0), row(1), "the next one takes another height");
    }
}
