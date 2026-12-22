//! Reactive: a six-armed ice crystal shoots out of the key you press. Held, its arms keep growing and branch;
//! let go, it thaws from the tips back to the key.

use led_core::{Direction, KeyState, Rgb};

use super::{
    super::lights::to_segment,
    super::space::{events, positions},
    super::touches::make_room,
    glow::{Glow, cover, seconds},
};
use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame};

/// Arm length in key units: at once, after a tap, and after a long hold.
const SPROUT: f32 = 0.8;
const TAPPED: f32 = 3.0;
const LONGEST: f32 = 7.5;
/// Key units a second: an arm shooting out, one growing on under a held key, one thawing.
const SHOOT: f32 = 11.0;
const GROW: f32 = 3.0;
const THAW: f32 = 1.9;
/// Seconds a crystal stands before it thaws.
const STAND: f32 = 0.35;
/// Thaws this much faster per newer crystal.
const CROWD: f32 = 0.9;
/// Arms after a tap in fast typing: `TAPPED` again once the last crystal is `REFILL` seconds old.
const HURRIED: f32 = 1.5;
const REFILL: f32 = 0.5;
/// Half the width of an arm.
const ARM: f32 = 0.16;
/// Where the side branches leave an arm, and their longest.
const BRANCHES: [f32; 2] = [2.4, 4.6];
const BRANCH: f32 = 1.7;
const MAX_CRYSTALS: usize = 10;

struct Crystal {
    pos: [f32; 2],
    held: bool,
    length: f32,
    /// How long the arms want to be, and are after a tap.
    goal: f32,
    age: f32,
    /// Its light: ice under newer ice dims.
    strength: f32,
    /// Seconds it has stood at its goal since the release.
    stood: f32,
}

impl Crystal {
    fn advance(&mut self, dt: f32, newer: usize) {
        self.age += dt;
        let strength = 1.0 / (1.0 + 0.55 * newer as f32);
        self.strength += (strength - self.strength) * (1.0 - (-8.0 * dt).exp());
        if self.held && self.length >= self.goal.min(TAPPED) {
            self.goal = (self.goal + GROW * dt).min(LONGEST);
        }
        if self.length < self.goal {
            self.length = (self.length + SHOOT * dt).min(self.goal);
        } else if !self.held {
            let faster = 1.0 + CROWD * newer as f32;
            self.stood += dt * faster;
            if self.stood > STAND {
                self.length -= THAW * dt * faster * (0.6 + self.length * 0.25);
                self.goal = self.length;
            }
        }
    }

    /// Light and place in the colour list at `[x, y]`.
    fn light(&self, [x, y]: [f32; 2]) -> (f32, f32) {
        let [dx, dy] = [x - self.pos[0], y - self.pos[1]];
        if dx.abs() > LONGEST + 1.0 {
            return (0.0, 0.0);
        }
        // Six arms are one arm mirrored: fold the key onto it. `u` runs along the arm, `v` to its side.
        let third = std::f32::consts::FRAC_PI_3;
        let angle = dy.atan2(dx);
        let off = angle - (angle / third).round() * third;
        let d = dx.hypot(dy);
        let p = [d * off.cos(), d * off.sin().abs()];
        let length = self.length.max(0.0);
        // Full on the arm itself, though it is thinner than a key.
        let arm = |d: f32| (cover(ARM - d) / cover(ARM)).min(1.0);
        let mut ice = arm(to_segment(p, [0.0, 0.0], [length, 0.0]).0);
        for from in BRANCHES {
            let long = ((length - from) * 0.8).min(BRANCH);
            if long > 0.0 {
                let tip = [from + long * third.cos(), long * third.sin()];
                ice = ice.max(0.7 * arm(to_segment(p, [from, 0.0], tip).0));
            }
        }
        // The growing or thawing tip glistens; behind it the arm is a little darker.
        let tip = (1.0 - (d - length).abs() / 1.3).max(0.0);
        let core = (1.0 - d).max(0.0);
        let level = ice * (0.62 + 0.38 * tip.max(core)) * (length * 2.5).min(1.0);
        // Dim ice is blue, not grey: its colour is one further along the list.
        (
            level * self.strength,
            (d - 0.4) / 2.6 - 0.3 * tip + 0.35 * (1.0 - ice) + 0.8 * (1.0 - self.strength),
        )
    }
}

pub(crate) struct FrostCrystals {
    colors: Vec<Rgb>,
    speed: f32,
    /// Oldest first.
    crystals: Vec<Crystal>,
}

impl FrostCrystals {
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, _direction: Direction) -> Self {
        Self {
            colors,
            speed,
            crystals: Vec::with_capacity(MAX_CRYSTALS),
        }
    }
}

impl Effect for FrostCrystals {
    /// The heart shows the first colour, the ends of the arms the last. `Next`: `At` while there is ice, then
    /// `OnInput`.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let dt = seconds(ctx, self.speed);
        let last = self.crystals.len().saturating_sub(1);
        for (i, crystal) in self.crystals.iter_mut().enumerate() {
            crystal.advance(dt, last - i);
        }
        self.crystals.retain(|c| c.length > 0.0);
        for (ev, pos) in events(ctx) {
            match ev.state {
                KeyState::Down => {
                    // The same key again freezes what is left there anew.
                    let mut length = SPROUT;
                    let goal = self.crystals.last().map_or(TAPPED, |c| {
                        HURRIED + (TAPPED - HURRIED) * (c.age / REFILL).min(1.0)
                    });
                    if let Some(i) = self.crystals.iter().position(|c| c.pos == pos) {
                        length = self.crystals.remove(i).length.max(SPROUT);
                    } else {
                        make_room(&mut self.crystals, MAX_CRYSTALS, |c| c.held);
                    }
                    self.crystals.push(Crystal {
                        pos,
                        held: true,
                        length,
                        goal,
                        stood: 0.0,
                        age: 0.0,
                        strength: 1.0,
                    });
                }
                KeyState::Up => {
                    for crystal in self.crystals.iter_mut().filter(|c| c.pos == pos) {
                        crystal.held = false;
                    }
                }
            }
        }
        for (px, pos) in out.iter_mut().zip(positions(ctx)) {
            let mut glow = Glow::default();
            for crystal in &self.crystals {
                let (level, at) = crystal.light(pos);
                glow.add(level, at);
            }
            glow.put_cooling(&self.colors, 0.95, px);
        }
        if self.crystals.is_empty() {
            Next::OnInput
        } else {
            next_frame(ctx.t)
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}
