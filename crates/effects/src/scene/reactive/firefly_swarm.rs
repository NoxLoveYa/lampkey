//! Reactive: a handful of fireflies. A press scares them apart and they gather again nearby; a held key is a
//! lamp they circle, the newest one when several are held. When typing stops they fly off.

use led_core::{KeyState, Rgb, dial::firefly_swarm};

use super::super::{
    noise::{hash, noise},
    space::{distance, events, positions},
    stepper::Stepper,
    tone::{gradient, smoothstep},
};
use crate::{
    Effect, FrameCtx, Next, Params, Rgba,
    builtin::{alpha, next_frame},
};

/// The most the setting allows.
const MAX_FLIES: usize = firefly_swarm::FLIES.max as usize;
/// Seconds per simulation step, and the most steps one frame takes.
const STEP: f32 = 1.0 / 60.0;
const MAX_STEPS: u32 = 12;
/// How far from its middle the resting swarm reaches, key units.
const REST: [f32; 2] = [4.2, 2.0];
/// The pull to a fly's place and the drag, per second.
const PULL: f32 = 7.0;
const DRAG: f32 = 3.4;
/// The scare: key units a second right at the key, and the reach over which it fades.
const SCARE: f32 = 16.0;
/// Seconds after a scare until they can be scared as much again, so fast typing does not chase them off.
const SHAKEN: f32 = 0.45;
const SCARE_REACH: f32 = 3.0;
/// The ring around a held key: turns a second, and seconds until a held key is a lamp.
const RING_RATE: f32 = 0.5;
const LAMP_AFTER: f32 = 0.3;
/// Seconds without a key until they leave, and that they take.
const STAY: f32 = 3.0;
const LEAVE: f32 = 1.6;
/// The key nearest to a fly has its full light; one this much further away, key units, has none.
const LIGHT: f32 = 0.3;
/// A fly this far from the nearest key is off the board.
const OFF: [f32; 2] = [0.6, 1.4];
/// How fast a key follows the light on it, per second whatever the speed: a fly leaves a short glow.
const GLOW_UP: f32 = 30.0;
const GLOW_DOWN: f32 = 16.0;
/// The light of a held key, after the flash of the press, and how fast that flash goes, per second.
const LAMP: f32 = 0.5;
const FLASH: f32 = 9.0;

#[derive(Clone, Copy, Default)]
struct Fly {
    pos: [f32; 2],
    speed: [f32; 2],
}

/// The light of one pressed key.
struct Press {
    pos: [f32; 2],
    flare: f32,
    held: bool,
}

pub(crate) struct FireflySwarm {
    colors: Vec<Rgb>,
    speed: f32,
    scare: f32,
    /// Radius of the ring around a held key, key units.
    ring: f32,
    /// Seconds without a key until they leave.
    stay: f32,
    steps: Stepper,
    flies: Vec<Fly>,
    /// Seconds since the swarm came; `None` while it is away.
    age: Option<f32>,
    /// The last key, and seconds since it was pressed.
    key: [f32; 2],
    since: f32,
    /// The middle of the swarm: follows the keys.
    home: [f32; 2],
    /// Whether `key` is down.
    held: bool,
    /// One per key that is down or still glows, oldest press first.
    presses: Vec<Press>,
    /// Per key: its light and place in the colour list.
    glow: Vec<(f32, f32)>,
}

impl FireflySwarm {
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
            scare: SCARE * dials.part(&firefly_swarm::SCARE),
            ring: dials.get(&firefly_swarm::RING),
            stay: STAY * dials.part(&firefly_swarm::STAY),
            steps: Stepper::new(STEP, MAX_STEPS),
            flies: vec![Fly::default(); dials.get(&firefly_swarm::FLIES) as usize],
            age: None,
            key: [0.0; 2],
            since: 0.0,
            home: [0.0; 2],
            held: false,
            presses: Vec::new(),
            glow: Vec::new(),
        }
    }

    fn press(&mut self, key: [f32; 2]) {
        let fresh = self.age.is_none();
        let calm = if fresh {
            1.0
        } else {
            (self.since / SHAKEN).clamp(0.15, 1.0)
        };
        if fresh {
            self.age = Some(0.0);
            self.home = key;
        }
        (self.key, self.since, self.held) = (key, 0.0, true);
        self.presses.retain(|p| p.pos != key);
        self.presses.push(Press {
            pos: key,
            flare: 1.0,
            held: true,
        });
        let count = self.flies.len() as f32;
        for (i, fly) in self.flies.iter_mut().enumerate() {
            let turn = (i as f32 + hash(i as i64, 1, 1)) / count * std::f32::consts::TAU;
            if fresh {
                // They were asleep under the key.
                *fly = Fly {
                    pos: [key[0] + turn.cos() * 0.3, key[1] + turn.sin() * 0.3],
                    speed: [0.0; 2],
                };
            }
            let d = distance(fly.pos, key);
            let away = if d > 0.05 {
                [(fly.pos[0] - key[0]) / d, (fly.pos[1] - key[1]) / d]
            } else {
                [turn.cos(), turn.sin()]
            };
            let wild = 0.6 + 0.6 * hash(i as i64, 2, 1);
            let scare = self.scare * (-d / SCARE_REACH).exp() * wild * calm;
            fly.speed[0] += away[0] * scare;
            // The board is low: less up and down, so they stay on it.
            fly.speed[1] += away[1] * scare * 0.6;
        }
    }

    /// Back to the newest key still down, which is a lamp at once.
    fn release(&mut self, key: [f32; 2]) {
        for press in self.presses.iter_mut().filter(|p| p.pos == key) {
            press.held = false;
        }
        if self.key != key {
            return;
        }
        match self.presses.iter().rev().find(|p| p.held) {
            Some(press) => (self.key, self.since) = (press.pos, LAMP_AFTER),
            None => self.held = false,
        }
    }

    fn step(&mut self, size: [f32; 2]) {
        let Some(age) = &mut self.age else { return };
        *age += STEP;
        let age = *age;
        if !self.held || self.since < LAMP_AFTER {
            self.since += STEP;
        }
        let lamp = self.held && self.since >= LAMP_AFTER;
        for press in &mut self.presses {
            let rest = if press.held { LAMP } else { 0.0 };
            press.flare += (rest - press.flare) * FLASH * STEP;
        }
        self.presses.retain(|p| p.held || p.flare > 0.004);
        let leaving = self.since > self.stay;
        for (home, key) in self.home.iter_mut().zip(self.key) {
            *home += (key - *home) * 2.0 * STEP;
        }
        let count = self.flies.len() as f32;
        for (i, fly) in self.flies.iter_mut().enumerate() {
            let n = i as i64;
            let place = if lamp {
                let turn = i as f32 / count + (age * RING_RATE).fract();
                let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
                [
                    self.key[0] + cos * self.ring * 1.15,
                    self.key[1] + sin * self.ring,
                ]
            } else if leaving {
                // Off over the nearer side, each its own way.
                let side = if self.home[0] < size[0] / 2.0 {
                    -1.0
                } else {
                    1.0
                };
                [
                    self.home[0] + side * (6.0 + 5.0 * hash(n, 4, 1)),
                    self.home[1] - 4.0 + 5.0 * hash(n, 5, 1),
                ]
            } else {
                // Each has its place in the swarm and drifts about it.
                let drift = |salt: f64| {
                    2.0 * noise(f64::from(age) * 0.55, i as f64 * 3.7 + 0.5, salt + 0.5) - 1.0
                };
                let turn = (i as f32 * 0.618).fract() * std::f32::consts::TAU;
                let out = ((i as f32 + 0.5) / count).sqrt();
                let middle = self.home[1].clamp(1.2, (size[1] - 1.2).max(1.2));
                [
                    self.home[0] + (turn.cos() * out + drift(1.0) * 0.4) * REST[0],
                    middle + (turn.sin() * out + drift(5.0) * 0.4) * REST[1],
                ]
            };
            let pull = if leaving { PULL * 0.35 } else { PULL };
            for (axis, goal) in place.into_iter().enumerate() {
                let to = (goal - fly.pos[axis]).clamp(-4.0, 4.0);
                fly.speed[axis] += (to * pull - fly.speed[axis] * DRAG) * STEP;
                fly.pos[axis] += fly.speed[axis] * STEP;
            }
        }
        if self.since > self.stay + LEAVE {
            self.age = None;
            self.glow.clear();
            self.presses.clear();
        }
    }
}

impl Effect for FireflySwarm {
    /// Every fly has its own place in the colour list and its own slow pulse. `Next`: `At` while they are
    /// there, then `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        if self.age.is_some() {
            for _ in 0..self.steps.steps(ctx.dt, self.speed) {
                self.step(ctx.size);
            }
        } else {
            self.steps.reset();
        }
        for (ev, pos) in events(ctx) {
            match ev.state {
                KeyState::Down => self.press(pos),
                KeyState::Up => self.release(pos),
            }
        }
        let Some(age) = self.age else {
            return Next::OnInput;
        };
        let fade = 1.0 - smoothstep(self.stay + LEAVE * 0.3, self.stay + LEAVE, self.since);
        // Those beyond the number of flies stay unread.
        let near: [f32; MAX_FLIES] = std::array::from_fn(|i| {
            let fly = self.flies.get(i).copied().unwrap_or_default();
            positions(ctx)
                .map(|pos| distance(pos, fly.pos))
                .fold(f32::MAX, f32::min)
        });
        let shine: [f32; MAX_FLIES] = std::array::from_fn(|i| {
            let phase = age * 0.45 + hash(i as i64, 7, 1);
            let pulse = 0.78 + 0.22 * (phase * std::f32::consts::TAU).sin();
            pulse * fade * (1.0 - smoothstep(OFF[0], OFF[1], near[i]))
        });
        let dt = ctx.dt.as_secs_f32();
        let (up, down) = (1.0 - (-GLOW_UP * dt).exp(), 1.0 - (-GLOW_DOWN * dt).exp());
        self.glow.resize(out.len(), (0.0, 0.0));
        for ((px, pos), glow) in out.iter_mut().zip(positions(ctx)).zip(&mut self.glow) {
            let mut best = (0.0, glow.1);
            for (i, fly) in self.flies.iter().enumerate() {
                let further = distance(pos, fly.pos) - near[i];
                let level = shine[i] * (1.0 - further / LIGHT).max(0.0);
                if level > best.0 {
                    best = (level, i as f32 / (self.flies.len() - 1) as f32);
                }
            }
            if best.0 > glow.0 {
                *glow = (glow.0 + (best.0 - glow.0) * up, best.1);
            } else {
                glow.0 += (best.0 - glow.0) * down;
            }
            let (mut level, mut at) = (glow.0 * fade.min(1.0), glow.1);
            for press in self.presses.iter().filter(|p| distance(pos, p.pos) < 0.7) {
                if press.flare > level {
                    (level, at) = (press.flare, 0.0);
                }
            }
            let a = alpha(level);
            if a > 0 {
                *px = Rgba::new(gradient::open(&self.colors, at), a);
            }
        }
        next_frame(ctx.t)
    }

    fn needs_input(&self) -> bool {
        true
    }
}
