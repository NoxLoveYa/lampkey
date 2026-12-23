//! Reactive: typing is the throttle of a flight through stars. They come out of the dark middle as streaks along
//! ten fixed lines, longer and faster as the keys come faster, and coast to a stop.

use led_core::{KeyState, Rgb, dial::warp};

use super::super::{
    canvas::Canvas,
    noise::hash,
    space::{distance, events, mix},
    tone::{gradient, smoothstep},
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// The lines out of the middle the stars fly along; fewer stars than that get one each.
const LINES: usize = 10;
/// What one press adds to the throttle (of what is missing to 1), and the seconds it takes to coast down.
const PUSH: f32 = 0.24;
const COAST: f32 = 0.9;
/// Trips from the middle to the edge per second at full throttle, and how much slower or faster a line is.
const PACE: f32 = 0.8;
const UNEVEN: f32 = 0.2;
/// The most stars a second that pass a key, at any speed and number: more would strobe.
const PASSES: f32 = 2.2;
/// Key units a star's streak is long: always, and more at full throttle.
const STREAK: f32 = 2.2;
const STRETCH: f32 = 2.6;
/// Key units from the middle over which a star comes up.
const RISE: [f32; 2] = [0.6, 2.0];
/// Seconds of scene time one frame may take; longer ones are cut.
const MAX_STEP: f32 = 0.15;
/// Seconds a pressed key glows.
const GLOW: f32 = 0.3;
const MAX_KEYS: usize = 12;

pub(crate) struct Warp {
    colors: Vec<Rgb>,
    speed: f32,
    stars: usize,
    /// Length of the streaks, of the usual.
    streak: f32,
    push: f32,
    coast: f32,
    keys: Touches,
    /// `0.0..=1.0`.
    throttle: f32,
    /// Trips flown since the last stop.
    flown: f32,
    canvas: Canvas,
}

impl Warp {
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
            stars: dials.get(&warp::STARS) as usize,
            streak: dials.part(&warp::STREAK),
            push: PUSH * dials.part(&warp::PUSH),
            coast: COAST * dials.part(&warp::COAST),
            keys: Touches::new(MAX_KEYS),
            throttle: 0.0,
            flown: 0.0,
            canvas: Canvas::new(),
        }
    }
}

impl Effect for Warp {
    /// Fast stars take the first colours, slow ones the last.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let dt = (ctx.dt.as_secs_f32() * self.speed).min(MAX_STEP);
        let held = self
            .keys
            .iter()
            .any(|k| k.times(ctx.t, self.speed).gone.is_none());
        if held {
            self.throttle += (1.0 - self.throttle) * (1.0 - (-dt / 0.8).exp());
        } else {
            self.throttle *= (-dt / self.coast).exp();
        }
        let lines = self.stars.min(LINES);
        let most = PASSES * lines as f32 / self.stars as f32;
        // `dt` runs at `speed`, the limit in real time.
        self.flown += dt * PACE.min(most / self.speed.max(1.0)) * self.throttle;
        for (ev, _) in events(ctx) {
            if ev.state == KeyState::Down {
                self.throttle += (1.0 - self.throttle) * self.push;
            }
        }
        self.keys.take(ctx);
        self.keys
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < GLOW));
        let seen = smoothstep(0.015, 0.16, self.throttle);
        self.canvas.begin(ctx);
        let middle = [ctx.size[0] * 0.5, ctx.size[1] * 0.5];
        for line in 0..lines {
            if seen <= 0.0 {
                break;
            }
            let end = on_rim(line as f32 / lines as f32, ctx.size);
            let long = distance(middle, end).max(0.1);
            // The stars of a line keep their distance: none ever passes another.
            let count = (line + 1) * self.stars / lines - line * self.stars / lines;
            let pace = 1.0 + UNEVEN * (2.0 * hash(line as i64, 1, 0) - 1.0);
            for i in 0..count {
                let start = hash(line as i64, 2, 0) + i as f32 / count as f32;
                let at = (self.flown * pace + start).fract();
                // Slow far away, fast close by. The way goes on past the edge, so the whole streak leaves.
                let length = (STREAK + STRETCH * self.throttle) * self.streak;
                let head = at.powf(1.5) * (long + length);
                let tail = (head - length).max(0.0);
                let level = seen * smoothstep(RISE[0], RISE[1], head) * (0.7 + 0.3 * self.throttle);
                let hue = 0.85 - self.throttle;
                let place = |d: f32| mix(middle, end, d / long);
                // One solid stroke that fades at its end only, a step cooler than the head: a pale colour at a low
                // level is grey.
                let cool = gradient::open(&self.colors, hue + 0.2 + 0.2 * self.throttle);
                let fade = mix(place(tail), place(head), 0.35);
                self.canvas
                    .wire(place(tail), fade, [0.0, level * 0.65], cool);
                self.canvas
                    .wire(fade, place(head), [level * 0.65, level * 0.9], cool);
                self.canvas
                    .dot(place(head), 0.85, level, gradient::open(&self.colors, hue));
            }
        }
        for key in self.keys.iter() {
            let n = key.times(ctx.t, self.speed);
            let level = n.gone.map_or(1.0, |g| 1.0 - g / GLOW);
            // It cools as it fades: white at a low level is grey.
            let color = gradient::open(&self.colors, 0.6 * (1.0 - level));
            self.canvas.dot(key.pos, 1.0, 0.9 * level * level, color);
        }
        self.canvas.show(out);
        if seen <= 0.0 && self.keys.iter().next().is_none() {
            (self.throttle, self.flown) = (0.0, 0.0);
            return Next::OnInput;
        }
        next_frame(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}

/// The point on the rim of a board of `size`, `turn` of the way round from the right. Even steps lie the same on
/// both sides of the middle.
fn on_rim(turn: f32, [w, h]: [f32; 2]) -> [f32; 2] {
    let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
    let out = 0.5 / sin.abs().max(cos.abs());
    [w * (0.5 + out * cos), h * (0.5 + out * sin)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{down, grid, ms, params, up};

    #[test]
    fn the_lines_end_on_the_rim() {
        let size = [15.0, 5.0];
        for line in 0..LINES {
            let [x, y] = on_rim(line as f32 / LINES as f32, size);
            let side = |v: f32, end: f32| v.abs() < 1e-3 || (v - end).abs() < 1e-3;
            assert!(side(x, 15.0) || side(y, 5.0), "{line}: {x} {y}");
            assert!((-1e-3..15.001).contains(&x) && (-1e-3..5.001).contains(&y));
        }
        assert_eq!(on_rim(0.0, size), [15.0, 2.5]);
    }

    #[test]
    fn a_released_key_cools_into_the_next_colour() {
        let grid = grid(1, 4);
        let red = Rgb::new(255, 0, 0);
        let mut warp = Warp::new(params(vec![Rgb::WHITE, red], 1.0));
        warp.stars = 0; // the key alone
        let mut at = |t: u64, input: &[_]| {
            let mut out = vec![Rgba::CLEAR; 4];
            warp.render(&grid.ctx(ms(t), ms(16), input), &mut out);
            out[0].rgb
        };
        assert_eq!(at(100, &[down(0, ms(100))]), Rgb::WHITE);
        at(150, &[up(0, ms(150))]);
        let fading = at(350, &[]);
        assert!(fading.g < fading.r, "{fading:?}");
    }
}
