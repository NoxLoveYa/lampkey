//! A stand-in for the compositor in engine tests, so they do not depend on what the effects crate renders.
//!
//! - `Static` fills the keyboard, `Paint` colors its keys; the last layer is drawn first, like the compositor.
//! - `Wave` animates: it asks to run again at once, so the engine's frame rate cap alone paces it, and it colors
//!   every key with the render time in milliseconds (`r` the high byte, `g` the low one, `b` 77), so a test reads
//!   the time of each frame from the frame itself.
//! - `Ripple` and `Fade` are reactive: they wait for keys. `Ripple` colors the keys pressed since the render
//!   white; `Fade` keeps the keys that are held white until their `Up` event arrives, then animates them for
//!   `FADE`: it asks to run again at once and colors each fading key with the render time (`r` the high byte,
//!   `g` the low one, `b` 99; see `fade_time`).

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use effects::{FrameCtx, Next};
use led_core::{EffectSpec, Frame, KeyId, KeyState, Layer, Rgb};

use super::scene::Renderer;

/// How long a released `Fade` key animates.
pub const FADE: Duration = Duration::from_millis(250);

struct TestRenderer {
    layers: Vec<Layer>,
    /// Keys `Fade` shows lit: down since its last `Down` event and not released.
    held: BTreeSet<KeyId>,
    /// Keys `Fade` animates, with the time they were released.
    fading: BTreeMap<KeyId, Duration>,
    animating: bool,
}

pub fn renderer(layers: &[Layer]) -> Box<dyn Renderer> {
    Box::new(TestRenderer {
        layers: layers.iter().filter(|l| l.enabled).cloned().collect(),
        held: BTreeSet::new(),
        fading: BTreeMap::new(),
        animating: false,
    })
}

/// The time a `Wave` frame was rendered at, from its colors.
pub fn wave_time(color: Rgb) -> Duration {
    Duration::from_millis(u64::from(color.r) << 8 | u64::from(color.g))
}

/// The color of a fading `Fade` key at render time `t`.
pub fn fade_color(t: Duration) -> Rgb {
    let ms = t.as_millis() as u64;
    Rgb::new((ms >> 8) as u8, ms as u8, 99)
}

/// Whether `color` is a fading `Fade` key.
pub fn is_fading(color: Rgb) -> bool {
    color.b == 99
}

impl Renderer for TestRenderer {
    fn render(&mut self, ctx: &FrameCtx) -> (Frame, Next) {
        for event in ctx.input {
            match event.state {
                KeyState::Down => {
                    self.fading.remove(&event.key);
                    self.held.insert(event.key);
                }
                KeyState::Up => {
                    if self.held.remove(&event.key) {
                        self.fading.insert(event.key, event.t);
                    }
                }
            };
        }
        self.fading.retain(|_, released| ctx.t < *released + FADE);
        let held = &self.held;
        let fading = &self.fading;
        let mut frame = Frame::filled(ctx.keys.len(), Rgb::BLACK);
        let mut next = Next::Static;
        for layer in self.layers.iter().rev() {
            match &layer.effect {
                EffectSpec::Static { colors, .. } => {
                    frame = Frame::filled(ctx.keys.len(), colors[0])
                }
                EffectSpec::Paint { keys } => {
                    for (slot, key) in ctx.keys.iter().enumerate() {
                        if let Some(color) = keys.get(key) {
                            frame.as_mut_slice()[slot] = *color;
                        }
                    }
                }
                EffectSpec::Wave { .. } => {
                    let ms = ctx.t.as_millis() as u64;
                    let color = Rgb::new((ms >> 8) as u8, ms as u8, 77);
                    frame = Frame::filled(ctx.keys.len(), color);
                    next = next.merge(Next::At(ctx.t));
                }
                EffectSpec::Ripple { .. } => {
                    for event in ctx.input.iter().filter(|e| e.state == KeyState::Down) {
                        if let Some(slot) = ctx.keys.iter().position(|k| *k == event.key) {
                            frame.as_mut_slice()[slot] = Rgb::WHITE;
                        }
                    }
                    next = next.merge(Next::OnInput);
                }
                EffectSpec::Fade { .. } => {
                    for (slot, key) in ctx.keys.iter().enumerate() {
                        if held.contains(key) {
                            frame.as_mut_slice()[slot] = Rgb::WHITE;
                        } else if fading.contains_key(key) {
                            frame.as_mut_slice()[slot] = fade_color(ctx.t);
                        }
                    }
                    let timer = if fading.is_empty() {
                        Next::OnInput
                    } else {
                        Next::At(ctx.t)
                    };
                    next = next.merge(timer);
                }
                _ => {}
            }
        }
        self.animating = !fading.is_empty();
        (frame, next)
    }

    fn reactive_animating(&self) -> bool {
        self.animating
    }

    fn needs_input(&self) -> bool {
        self.layers.iter().any(|l| {
            matches!(
                l.effect,
                EffectSpec::Ripple { .. } | EffectSpec::Fade { .. }
            )
        })
    }
}
