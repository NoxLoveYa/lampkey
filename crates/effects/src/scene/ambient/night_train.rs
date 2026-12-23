//! A lit train passes: a headlight, coaches with windows, a red tail light. Then the board waits for the next one.

use led_core::{Rgb, dial::night_train};

use super::super::{
    laps::mix,
    lights::{Light, cycle},
    space::{positions, time},
    tone::{alpha, dim, smoothstep},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Keys a second once it has gathered way, the part of it a train enters with, and the seconds until it has.
const PACE: f32 = 6.8;
const ENTER: f32 = 0.45;
const RAMP: f32 = 2.4;
/// Seconds into the first run at which the effect starts, so the headlight is there at once.
const START: f64 = 1.07;
/// Key units from one coach to the next, and the most windows a second that pass a key. A fast train is a longer one.
const PITCH: f32 = 3.0;
const WINDOWS: f32 = 2.0;
/// Key units the headlight reaches ahead and the tail light lingers behind.
const BEAM: f32 = 3.0;
const TRAIL: f32 = 2.4;
/// Real seconds into a wait at which the headlight of the next train shows far off.
const FAR: f32 = 3.0;

pub(crate) struct NightTrain {
    colors: Vec<Rgb>,
    speed: f32,
    coaches: f32,
    /// How much longer than usual a coach is.
    stretch: f32,
    /// Real seconds.
    wait: f32,
    shine: f32,
    both_ways: bool,
}

/// What a key at some place along the train has of it, without regard to its row.
struct Part {
    light: Light,
    /// How much of a coach stands there, lit or not.
    coach: f32,
}

impl NightTrain {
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
            coaches: dials.get(&night_train::COACHES),
            stretch: (PACE * speed / WINDOWS / PITCH).max(1.0),
            wait: dials.get(&night_train::WAIT),
            shine: dials.part(&night_train::SHINE),
            both_ways: dials.get(&night_train::WAYS) == 0.0,
        }
    }

    fn length(&self) -> f32 {
        self.coaches * PITCH * self.stretch
    }

    /// The headlight, then a colour per coach and over again, the tail light. With two colours the windows have the
    /// second, with one all have it.
    fn lamp(&self) -> Rgb {
        self.colors.first().copied().unwrap_or(Rgb::BLACK)
    }

    fn tail(&self) -> Rgb {
        self.colors.last().copied().unwrap_or(Rgb::BLACK)
    }

    fn window(&self, coach: usize) -> Rgb {
        match self.colors.as_slice() {
            [_, windows @ .., _] if !windows.is_empty() => windows[coach % windows.len()],
            _ => self.tail(),
        }
    }

    /// `ahead` is how far in front of the train the place is, in key units, negative along it. `soft` is half the
    /// width of a window's edge.
    fn part(&self, ahead: f32, soft: f32) -> Part {
        let k = self.stretch;
        let along = -ahead;
        let (mut light, mut coach) = (Light::DARK, 0.0);
        if (0.0..self.length()).contains(&along) {
            let number = (along / (PITCH * k)).floor();
            // From the middle of the coach, which is two keys long with one clear key behind it.
            let off = (along - number * PITCH * k - k).abs();
            let window = smoothstep(0.75 * k + soft, 0.75 * k - soft, off);
            light.brighten(window, || self.window(number as usize));
            coach = smoothstep(k + 0.2, k - 0.1, off);
        }
        // Both lamps join the window next to them: a dark gap there would be one more flash on every key.
        if ahead >= -0.25 * k - 0.45 {
            light.brighten(1.0 - (ahead - 0.3).max(0.0) / BEAM, || self.lamp());
        }
        let behind = along - self.length() + 1.25 * k - 0.55;
        if behind >= -0.5 {
            let left = (1.0 - (behind - 0.5).max(0.0) / TRAIL).max(0.0);
            light.brighten(left.powf(1.6), || self.tail());
        }
        Part { light, coach }
    }
}

/// How far the front of a train has come `s` seconds after it entered, in key units, and when it is `way` far.
fn way(s: f32) -> f32 {
    let gained = (1.0 - ENTER)
        * if s < RAMP {
            s * s / (2.0 * RAMP)
        } else {
            s - RAMP / 2.0
        };
    PACE * (ENTER * s + gained)
}

fn when(way: f32) -> f32 {
    way / PACE + (1.0 - ENTER) * RAMP / 2.0
}

impl Effect for NightTrain {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let t = time(ctx, self.speed);
        let [w, h] = ctx.size;
        let run = when(BEAM + w + self.length() + TRAIL);
        let period = run + self.wait * self.speed;
        let (n, f) = cycle((t + START) / f64::from(period));
        let at = f * period;
        let left = self.both_ways && n.rem_euclid(2) == 1;
        // A train starts as far off the board as its headlight reaches.
        let front = way(at) - BEAM;
        // Between two trains the headlight of the next one shows where it will enter, and stays until it is there.
        let (from_right, waited, stays) = if at < run {
            (left, self.wait, smoothstep(1.5, 0.0, front))
        } else {
            (self.both_ways && !left, (at - run) / self.speed, 1.0)
        };
        let far = mix([0.2, 0.6], (waited / self.wait).clamp(0.0, 1.0).powi(3))
            * smoothstep(FAR, FAR + 1.0, waited)
            * stays;
        // The line between the two rows it runs along.
        let track = (h * 0.4).round();
        for (px, [x, y]) in out.iter_mut().zip(positions(ctx)) {
            let on = smoothstep(1.15, 0.85, (y - track).abs());
            let mut light = Light::DARK;
            let mut coach = 0.0;
            if at < run {
                let ahead = if left { w - x } else { x } - front;
                if on > 0.0 {
                    let part = self.part(ahead, 0.3);
                    light.brighten(part.light.level * on, || part.light.color);
                    coach = part.coach * on;
                } else if h > 2.0 && y > h - 1.0 {
                    let part = self.part(ahead, 0.7);
                    light.brighten(part.light.level * self.shine, || part.light.color);
                }
            }
            let inward = if from_right { w - x } else { x };
            light.brighten(far * smoothstep(1.9, 0.7, inward) * on, || self.lamp());
            // A coach is there where it is dark too: with the mix mode Cover it hides what is below.
            let there = 1.0 - (1.0 - coach) * (1.0 - light.level.min(1.0));
            *px = match alpha(there) {
                0 => Rgba::CLEAR,
                a => Rgba::new(dim(light.color, light.level / there), a),
            };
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

    /// The far headlight grows into the near one: no dark moment and no jump.
    #[test]
    fn the_next_train_enters_smoothly() {
        let mut scene = NightTrain::new(Params {
            colors: vec![Rgb::WHITE],
            speed: 1.0,
            direction: Direction::Right,
            dials: Dials::default(),
        });
        let g = grid(5, 15);
        let mut out = vec![Rgba::CLEAR; 5 * 15];
        let mut last: Option<Vec<f32>> = None;
        // It starts after 10.8 seconds.
        for frame in 600..690 {
            let now = Duration::from_secs_f64(f64::from(frame) / 60.0);
            scene.render(&g.ctx(now, Duration::ZERO, &[]), &mut out);
            let light = |p: &Rgba| f32::from(p.rgb.r) / 255.0 * f32::from(p.a);
            let lights: Vec<f32> = out.iter().map(light).collect();
            assert!(lights.iter().any(|&l| l > 80.0), "dark at {now:?}");
            for (now, last) in lights.iter().zip(last.iter().flatten()) {
                assert!((now - last).abs() < 26.0, "a jump in frame {frame}");
            }
            last = Some(lights);
        }
    }

    #[test]
    fn a_train_gathers_way_without_a_jump_and_is_through_when_it_says() {
        assert_eq!(way(0.0), 0.0);
        for i in 1..600 {
            let step = way(i as f32 / 60.0) - way((i - 1) as f32 / 60.0);
            assert!(step >= PACE * ENTER / 60.0 - 1e-3, "slower at {i}");
            assert!(step <= PACE / 60.0 + 1e-3, "faster at {i}");
        }
        for far in [20.0, 33.4, 90.0] {
            assert!((way(when(far)) - far).abs() < 1e-3, "{far}");
        }
    }
}
