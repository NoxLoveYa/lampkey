//! Reactive: typing is the throttle of a flight through stars. Points crawl out from the middle, stretch into
//! streaks as the keys come faster, and coast to a stop.

use led_core::{Direction, KeyState, Rgb};

use super::super::{
    canvas::Canvas,
    noise::hash,
    space::{events, mix},
    tone::{gradient, smoothstep},
    touches::Touches,
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Stars in flight.
const STARS: i64 = 15;
/// What one press adds to the throttle (of what is missing to 1), and the seconds it takes to coast down.
const PUSH: f32 = 0.24;
const COAST: f32 = 0.9;
/// Trips from the middle to the edge per second at full throttle.
const PACE: f32 = 0.75;
/// Seconds of scene time one frame may take; longer ones are cut.
const MAX_STEP: f32 = 0.15;
/// Seconds a pressed key glows.
const GLOW: f32 = 0.3;
const MAX_KEYS: usize = 12;

pub(crate) struct Warp {
    colors: Vec<Rgb>,
    speed: f32,
    keys: Touches,
    /// `0.0..=1.0`.
    throttle: f32,
    /// Trips flown since the last stop.
    flown: f32,
    canvas: Canvas,
}

impl Warp {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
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
            self.throttle *= (-dt / COAST).exp();
        }
        self.flown += dt * PACE * self.throttle;
        for (ev, _) in events(ctx) {
            if ev.state == KeyState::Down {
                self.throttle += (1.0 - self.throttle) * PUSH;
            }
        }
        self.keys.take(ctx);
        self.keys
            .retain(ctx.t, self.speed, |n| n.gone.is_none_or(|g| g < GLOW));
        let seen = smoothstep(0.015, 0.16, self.throttle);
        self.canvas.begin(ctx);
        let middle = [ctx.size[0] * 0.5, ctx.size[1] * 0.5];
        for i in 0..STARS {
            if seen <= 0.0 {
                break;
            }
            let trip = self.flown * (0.7 + 0.6 * hash(i, 1, 0)) + hash(i, 2, 0);
            let lap = trip.floor();
            let at = trip - lap;
            // Where it leaves the board: evenly round the rim.
            let share = (i as f32 + hash(i, 3, lap as i64)) / STARS as f32;
            let rim = share * 2.0 * (ctx.size[0] + ctx.size[1]);
            let end = on_rim(rim, ctx.size);
            // Slow far away, fast close by; the tail is where it was a moment ago.
            let far = |u: f32| u.max(0.0).powf(1.7) * 1.15;
            let tail = far(at - 0.015 - 0.26 * self.throttle);
            let head = far(at);
            let near = smoothstep(0.03, 0.4, at);
            let level = seen * near * (0.65 + 0.35 * self.throttle);
            let hue = 1.0 - self.throttle * 1.1 + 0.4 * (1.0 - near);
            let (from, to) = (mix(middle, end, tail), mix(middle, end, head));
            // The tail one step cooler than the head: a pale colour at a low level is grey.
            let cool = gradient::open(&self.colors, hue + 0.75);
            self.canvas.wire(from, to, [0.0, level * 0.75], cool);
            self.canvas
                .dot(to, 0.8, level, gradient::open(&self.colors, hue));
        }
        for key in self.keys.iter() {
            let n = key.times(ctx.t, self.speed);
            let level = n.gone.map_or(1.0, |g| 1.0 - g / GLOW);
            let color = gradient::open(&self.colors, 0.0);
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

/// The point `walk` key units round the rim of a board of `size`, from its top left corner.
fn on_rim(walk: f32, [w, h]: [f32; 2]) -> [f32; 2] {
    if walk < w {
        [walk, 0.0]
    } else if walk < w + h {
        [w, walk - w]
    } else if walk < 2.0 * w + h {
        [walk - w - h, h]
    } else {
        [0.0, walk - 2.0 * w - h]
    }
}
