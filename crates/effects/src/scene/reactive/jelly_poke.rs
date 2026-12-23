//! Reactive: a jelly under each key you press. Held, it is pushed flat and wide with a dent in the middle;
//! let go, it springs up and wobbles wide and tall until it sinks away.

use led_core::{KeyState, Rgb, dial::jelly_poke};

use super::{
    super::touches::make_room,
    super::{
        space::{events, positions},
        stepper::Stepper,
        tone::{alpha, gradient},
    },
    glow::{cover, seconds},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds per simulation step, and the most steps one frame takes.
const STEP: f32 = 1.0 / 120.0;
const MAX_STEPS: u32 = 24;
/// The part of its radius a press starts with.
const START: f32 = 0.6;
/// How flat a held key pushes it: this much wider, and as much lower.
const FLAT: f32 = 0.42;
/// The spring: turns per second squared (as radians), and its drag.
const SPRING: f32 = 200.0;
const DRAG: f32 = 4.6;
/// Seconds a free jelly lives, and how much faster it goes for each newer one.
const LIFE: f32 = 1.7;
const CROWD: f32 = 0.9;
/// How much newer jellies push an older one together.
const SQUEEZE: f32 = 0.4;
const MAX_JELLIES: usize = 8;

/// The jelly itself, from the settings.
#[derive(Clone, Copy)]
struct Gel {
    /// At rest, key units.
    radius: f32,
    flat: f32,
    drag: f32,
    life: f32,
}

struct Jelly {
    pos: [f32; 2],
    held: bool,
    /// Above 0 it is wide and low, below 0 narrow and tall; and how fast that changes.
    squash: f32,
    squash_v: f32,
    size: f32,
    size_v: f32,
    /// 1 to 0, once released.
    life: f32,
}

impl Jelly {
    fn step(&mut self, gel: Gel, newer: usize) {
        let rest = if self.held { gel.flat } else { 0.0 };
        self.squash_v += ((rest - self.squash) * SPRING - self.squash_v * gel.drag) * STEP;
        self.squash += self.squash_v * STEP;
        let room = 1.0 / (1.0 + SQUEEZE * newer as f32);
        self.size_v += ((room - self.size) * SPRING - self.size_v * DRAG * 2.5) * STEP;
        self.size += self.size_v * STEP;
        if !self.held {
            self.life -= STEP / gel.life * (1.0 + CROWD * newer as f32);
        }
    }

    /// How much of `[x, y]` it covers, its light there and the place in the colour list.
    fn light(&self, gel: Gel, [x, y]: [f32; 2]) -> (f32, f32, f32) {
        // It sinks at the end: smaller and dimmer.
        let fade = (self.life * 2.2).min(1.0);
        let radius = gel.radius * self.size * (0.55 + 0.45 * fade);
        let stretch = (1.0 + self.squash).max(0.4);
        let out =
            ((x - self.pos[0]) / stretch).hypot((y - self.pos[1]) * stretch) / radius.max(0.1);
        let body = cover((1.0 - out) * radius);
        // A clear body with a bright skin; the middle is dark while dented and flares as it springs up.
        let skin = (1.0 - ((out - 0.85) / 0.4).powi(2)).max(0.0);
        let bulge = (0.32 - self.squash * 1.5) * (1.0 - out).max(0.0);
        let level = fade * (0.16 + 0.84 * skin + bulge).clamp(0.2, 1.0);
        // The first colour only where it is bright: dimmed, a pale one would look dirty.
        let at = (out * 0.9 + self.squash * 0.4).max(0.85 - level);
        (body, level, at.clamp(0.0, 1.0))
    }
}

pub(crate) struct JellyPoke {
    colors: Vec<Rgb>,
    speed: f32,
    gel: Gel,
    steps: Stepper,
    /// Oldest first.
    jellies: Vec<Jelly>,
}

impl JellyPoke {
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
            gel: Gel {
                radius: dials.get(&jelly_poke::SIZE),
                flat: FLAT * dials.part(&jelly_poke::SQUASH),
                drag: DRAG / dials.part(&jelly_poke::WOBBLE),
                life: LIFE * dials.part(&jelly_poke::STAY),
            },
            steps: Stepper::new(STEP, MAX_STEPS),
            jellies: Vec::with_capacity(MAX_JELLIES),
        }
    }

    fn press(&mut self, pos: [f32; 2]) {
        // The same key again pokes the jelly that is still there.
        if let Some(i) = self.jellies.iter().position(|j| j.pos == pos) {
            let mut jelly = self.jellies.remove(i);
            jelly.held = true;
            jelly.life = 1.0;
            jelly.size = jelly.size.max(START);
            self.jellies.push(jelly);
            return;
        }
        make_room(&mut self.jellies, MAX_JELLIES, |j| j.held);
        self.jellies.push(Jelly {
            pos,
            held: true,
            squash: -0.1,
            squash_v: 0.0,
            size: START,
            size_v: 0.0,
            life: 1.0,
        });
    }
}

impl Effect for JellyPoke {
    /// The skin of each jelly is bright, its body clear. `Next`: `At` while one is there, then `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        if self.jellies.is_empty() {
            self.steps.reset();
        } else {
            for _ in 0..self.steps.steps(ctx.dt, self.speed) {
                let last = self.jellies.len() - 1;
                for (i, jelly) in self.jellies.iter_mut().enumerate() {
                    jelly.step(self.gel, last - i);
                }
            }
            // A long frame is cut short by the stepper; its time still counts.
            let rest = seconds(ctx, self.speed) - STEP * MAX_STEPS as f32;
            if rest > 0.0 {
                for jelly in self.jellies.iter_mut().filter(|j| !j.held) {
                    jelly.life -= rest / self.gel.life;
                }
            }
            self.jellies.retain(|j| j.life > 0.0);
        }
        for (ev, pos) in events(ctx) {
            match ev.state {
                KeyState::Down => self.press(pos),
                KeyState::Up => {
                    for jelly in self.jellies.iter_mut().filter(|j| j.pos == pos) {
                        jelly.held = false;
                    }
                }
            }
        }
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let (mut level, mut hue) = (0.0, 0.0);
            for jelly in &self.jellies {
                // A newer one lies on the older ones, so its shape stays clear in fast typing.
                let (body, light, at) = jelly.light(self.gel, pos);
                hue += (at - hue) * if level > 0.0 { body } else { 1.0 };
                level += (light - level) * body;
            }
            let a = alpha(level);
            if a > 0 {
                *px = Rgba::new(gradient::open(&self.colors, hue), a);
            }
        }
        if self.jellies.is_empty() {
            Next::OnInput
        } else {
            next_frame(ctx.t)
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}
