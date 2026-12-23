//! Reactive: an ice crystal shoots out of the key you press. Held, its arms keep growing and branch;
//! let go, it thaws from the tips back to the key.

use led_core::{KeyState, Rgb, dial::frost_crystals};

use super::{
    super::lights::to_segment,
    super::space::{events, positions},
    super::touches::make_room,
    glow::{Glow, cover, seconds},
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Arm length in key units: at once, and after a long hold.
const SPROUT: f32 = 0.8;
const LONGEST: f32 = 7.5;
/// Key units a second: an arm shooting out, one growing on under a held key, one thawing.
const SHOOT: f32 = 11.0;
const GROW: f32 = 3.0;
const THAW: f32 = 1.9;
/// Seconds a crystal stands before it thaws.
const STAND: f32 = 0.35;
/// Thaws this much faster per newer crystal.
const CROWD: f32 = 0.9;
/// The part of its arms a tap gets in fast typing: all of them once the last crystal is `REFILL` seconds old.
const HURRIED: f32 = 0.5;
const REFILL: f32 = 0.5;
/// Half the width of an arm.
const ARM: f32 = 0.16;
/// Where the side branches leave an arm, and their longest.
const BRANCHES: [f32; 2] = [2.4, 4.6];
const BRANCH: f32 = 1.7;
const MAX_CRYSTALS: usize = 10;

/// The ice itself, from the settings.
#[derive(Clone, Copy)]
struct Ice {
    /// Arm length after a tap, key units.
    tapped: f32,
    /// The angle between two arms.
    sector: f32,
    /// Side branches, of the usual.
    branch: f32,
    /// Seconds, and key units a second.
    stand: f32,
    thaw: f32,
}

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
    fn advance(&mut self, ice: Ice, dt: f32, newer: usize) {
        self.age += dt;
        let strength = 1.0 / (1.0 + 0.55 * newer as f32);
        self.strength += (strength - self.strength) * (1.0 - (-8.0 * dt).exp());
        if self.held && self.length >= self.goal.min(ice.tapped) {
            self.goal = (self.goal + GROW * dt).min(LONGEST);
        }
        if self.length < self.goal {
            self.length = (self.length + SHOOT * dt).min(self.goal);
        } else if !self.held {
            let faster = 1.0 + CROWD * newer as f32;
            self.stood += dt * faster;
            if self.stood > ice.stand {
                self.length -= ice.thaw * dt * faster * (0.6 + self.length * 0.25);
                self.goal = self.length;
            }
        }
    }

    /// Light and place in the colour list at `[x, y]`.
    fn light(&self, look: Ice, [x, y]: [f32; 2]) -> (f32, f32) {
        let [dx, dy] = [x - self.pos[0], y - self.pos[1]];
        if dx.abs() > LONGEST + 1.0 {
            return (0.0, 0.0);
        }
        // The arms are one arm mirrored: fold the key onto it. `u` runs along the arm, `v` to its side.
        let angle = dy.atan2(dx);
        let off = angle - (angle / look.sector).round() * look.sector;
        let d = dx.hypot(dy);
        let p = [d * off.cos(), d * off.sin().abs()];
        let length = self.length.max(0.0);
        // Full on the arm itself, though it is thinner than a key.
        let arm = |d: f32| (cover(ARM - d) / cover(ARM)).min(1.0);
        let mut ice = arm(to_segment(p, [0.0, 0.0], [length, 0.0]).0);
        let third = std::f32::consts::FRAC_PI_3;
        for from in BRANCHES {
            let long = ((length - from) * 0.8).min(BRANCH) * look.branch;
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
    ice: Ice,
    /// Oldest first.
    crystals: Vec<Crystal>,
}

impl FrostCrystals {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let stay = dials.part(&frost_crystals::STAY);
        Self {
            colors,
            speed,
            ice: Ice {
                tapped: dials.get(&frost_crystals::SIZE),
                sector: std::f32::consts::TAU / dials.get(&frost_crystals::ARMS),
                branch: dials.part(&frost_crystals::BRANCH),
                stand: STAND * stay,
                thaw: THAW / stay,
            },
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
            crystal.advance(self.ice, dt, last - i);
        }
        self.crystals.retain(|c| c.length > 0.0);
        for (ev, pos) in events(ctx) {
            match ev.state {
                KeyState::Down => {
                    // The same key again freezes what is left there anew.
                    let mut length = SPROUT;
                    let (tapped, hurried) = (self.ice.tapped, self.ice.tapped * HURRIED);
                    let goal = self.crystals.last().map_or(tapped, |c| {
                        hurried + (tapped - hurried) * (c.age / REFILL).min(1.0)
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
                let (level, at) = crystal.light(self.ice, pos);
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
