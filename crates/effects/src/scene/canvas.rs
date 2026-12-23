//! A frame to draw light on: points, streaks and fields of light that add up per key.

use led_core::Rgb;

use super::{
    space::positions,
    tone::{alpha, smoothstep},
};
use crate::{FrameCtx, Rgba};

/// The furthest a key may be from a thin line and get some of its light.
const WIRE: f32 = 0.75;

/// Light below this is left out: LEDs show near-black as a dirty colour.
const DARK: f32 = 0.025;

/// The light collected at one key.
struct Spot {
    pos: [f32; 2],
    /// Colours times their weight, and the weights. The weight is the level squared: the stronger light keeps its
    /// own colour, two far apart on the wheel do not mix to grey.
    rgb: [f32; 3],
    sum: f32,
    /// What is left to full light: levels add up like in a screen blend, never past 1.
    rest: f32,
    /// How far black hides the layer below, `0.0..=1.0`.
    veil: f32,
}

impl Spot {
    fn add(&mut self, level: f32, color: Rgb) {
        let level = level.clamp(0.0, 1.0);
        let weight = level * level;
        self.sum += weight;
        self.rest *= 1.0 - level;
        for (sum, c) in self.rgb.iter_mut().zip([color.r, color.g, color.b]) {
            *sum += f32::from(c) * weight;
        }
    }
}

/// A frame to draw light on.
pub(crate) struct Canvas {
    spots: Vec<Spot>,
}

impl Canvas {
    pub(crate) fn new() -> Self {
        Self { spots: Vec::new() }
    }

    /// Starts a dark frame.
    pub(crate) fn begin(&mut self, ctx: &FrameCtx) {
        self.spots.clear();
        self.spots.extend(positions(ctx).map(|pos| Spot {
            pos,
            rgb: [0.0; 3],
            sum: 0.0,
            rest: 1.0,
            veil: 0.0,
        }));
    }

    /// A round soft point: `level` at `at`, 0 at `radius`.
    pub(crate) fn dot(&mut self, at: [f32; 2], radius: f32, level: f32, color: Rgb) {
        self.streak(at, at, radius, [level, level], color);
    }

    /// A soft line of half width `radius`, its level running from `levels[0]` at `from` to `levels[1]` at `to`.
    pub(crate) fn streak(
        &mut self,
        from: [f32; 2],
        to: [f32; 2],
        radius: f32,
        levels: [f32; 2],
        color: Rgb,
    ) {
        if levels[0].max(levels[1]) <= DARK || radius <= 0.0 {
            return;
        }
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let len2 = dx * dx + dy * dy;
        let (left, right) = (from[0].min(to[0]) - radius, from[0].max(to[0]) + radius);
        let (top, bottom) = (from[1].min(to[1]) - radius, from[1].max(to[1]) + radius);
        for spot in &mut self.spots {
            let [x, y] = spot.pos;
            if x <= left || x >= right || y <= top || y >= bottom {
                continue;
            }
            let f = if len2 > 1e-6 {
                (((x - from[0]) * dx + (y - from[1]) * dy) / len2).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let (ex, ey) = (x - from[0] - dx * f, y - from[1] - dy * f);
            let d2 = (ex * ex + ey * ey) / (radius * radius);
            if d2 < 1.0 {
                let level = levels[0] + (levels[1] - levels[0]) * f;
                spot.add(level * (1.0 - d2) * (1.0 - d2), color);
            }
        }
    }

    /// A thin line, one key wide without gaps: in each column (or row, for a steep one) the nearest key.
    pub(crate) fn wire(&mut self, from: [f32; 2], to: [f32; 2], levels: [f32; 2], color: Rgb) {
        if levels[0].max(levels[1]) <= DARK {
            return;
        }
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let steep = dy.abs() > dx.abs();
        let run = if steep { dy } else { dx };
        if run.abs() < 0.05 {
            return;
        }
        // Past this box around the segment no key is near enough to be lit.
        let (left, right) = (from[0].min(to[0]) - WIRE, from[0].max(to[0]) + WIRE);
        let (top, bottom) = (from[1].min(to[1]) - WIRE, from[1].max(to[1]) + WIRE);
        for spot in &mut self.spots {
            let [x, y] = spot.pos;
            if x < left || x > right || y < top || y > bottom {
                continue;
            }
            let [x, y] = [x - from[0], y - from[1]];
            let f = if steep { y / run } else { x / run };
            if !(0.0..=1.0).contains(&f) {
                continue;
            }
            // Rows are one key apart, but in a row some keys are wider: a steep line reaches a little further.
            let near = if steep {
                smoothstep(WIRE, 0.5, (x - f * dx).abs())
            } else {
                smoothstep(0.6, 0.42, (y - f * dy).abs())
            };
            spot.add(near * (levels[0] + (levels[1] - levels[0]) * f), color);
        }
    }

    /// Light from a function of the key's position: its level and colour, or `None` for dark.
    pub(crate) fn paint(&mut self, mut light: impl FnMut([f32; 2]) -> Option<(f32, Rgb)>) {
        for spot in &mut self.spots {
            if let Some((level, color)) = light(spot.pos) {
                spot.add(level, color);
            }
        }
    }

    /// Hides the layers below behind black, by a function of the key's position.
    pub(crate) fn veil(&mut self, mut cover: impl FnMut([f32; 2]) -> f32) {
        for spot in &mut self.spots {
            spot.veil = spot.veil.max(cover(spot.pos).clamp(0.0, 1.0));
        }
    }

    pub(crate) fn show(&self, out: &mut [Rgba]) {
        for (px, spot) in out.iter_mut().zip(&self.spots) {
            let level = 1.0 - spot.rest;
            let level = if level > DARK { level } else { 0.0 };
            let cover = level.max(spot.veil);
            let a = alpha(cover);
            if a > 0 {
                // The colour is laid over with `cover`, so what the veil adds must be taken out of it.
                let scale = level / cover / spot.sum.max(1e-9);
                let ch = |c: f32| (c * scale).round() as u8;
                *px = Rgba::new(
                    Rgb::new(ch(spot.rgb[0]), ch(spot.rgb[1]), ch(spot.rgb[2])),
                    a,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use led_core::{Direction, KeyEvent, KeyState, Scene};

    use super::*;
    use crate::{
        KeyGrid, Params,
        scene::build,
        testing::{board_60, grid, light, ms, named},
    };

    /// The scenes drawn on the canvas.
    const SCENES: [Scene; 12] = [
        Scene::Supernova,
        Scene::GravityWell,
        Scene::Constellation,
        Scene::Warp,
        Scene::MeteorStrike,
        Scene::Fireworks,
        Scene::Sparks,
        Scene::Lightning,
        Scene::Shockwave,
        Scene::Portal,
        Scene::Dominoes,
        Scene::Echo,
    ];

    #[test]
    fn the_canvas_adds_light_and_hides_what_is_below() {
        let g = grid(1, 4);
        let mut canvas = Canvas::new();
        canvas.begin(&g.ctx(ms(0), ms(0), &[]));
        canvas.streak([0.5, 0.5], [2.5, 0.5], 1.0, [0.0, 1.0], Rgb::WHITE);
        canvas.veil(|[x, _]| if x > 3.0 { 1.0 } else { 0.0 });
        let mut out = vec![Rgba::CLEAR; 4];
        canvas.show(&mut out);
        assert_eq!(out[0], Rgba::CLEAR);
        assert_eq!(out[1], Rgba::new(Rgb::WHITE, 128));
        assert_eq!(out[2], Rgba::opaque(Rgb::WHITE));
        assert_eq!(out[3], Rgba::opaque(Rgb::BLACK));
    }

    /// Ten presses a second in white, the worst case: the board keeps its dark keys.
    #[test]
    fn typing_and_holding_stay_readable() {
        let g = KeyGrid::from_layout(&board_60());
        // A stride picks the order of the keys: across the board, or row by row.
        let typing = |stride: usize| -> Vec<(usize, usize, KeyState)> {
            (0..30)
                .flat_map(|i| {
                    let slot = (i * stride + 5) % 60;
                    [
                        (i * 6, slot, KeyState::Down),
                        (i * 6 + 4, slot, KeyState::Up),
                    ]
                })
                .collect()
        };
        let scripts = [
            ("typing across", typing(23)),
            ("typing in rows", typing(7)),
            ("typing far apart", typing(37)),
            ("holding", vec![(0, 32, KeyState::Down)]),
        ];
        for scene in SCENES {
            for (gesture, script) in &scripts {
                let mut effect = build(scene, Params::new(vec![Rgb::WHITE], 1.0, Direction::Right));
                let mut dark = 0.0;
                for frame in 0..180 {
                    let t = ms(16) * frame as u32;
                    let keys = g.ctx(t, ms(16), &[]).keys;
                    let input: Vec<KeyEvent> = script
                        .iter()
                        .filter(|e| e.0 == frame)
                        .map(|e| named(keys[e.1].base(), e.2, t))
                        .collect();
                    let mut out = vec![Rgba::CLEAR; g.len()];
                    effect.render(&g.ctx(t, ms(16), &input), &mut out);
                    if frame >= 60 {
                        let n = out.iter().filter(|px| light(**px) < 0.08).count();
                        dark += n as f32 / g.len() as f32 / 120.0;
                    }
                }
                assert!(
                    dark > 0.35,
                    "{scene:?}, {gesture}: only {dark} of the board is dark"
                );
            }
        }
    }
}
