//! Layers to one frame: each layer's effect is rendered, scaled by the layer's brightness, and
//! mixed into the layers below by its [`BlendMode`], with its opacity and mask.

use std::collections::BTreeSet;

use led_core::{BlendMode, EffectSpec, Frame, KeyId, Layer, Rgb, key::in_set};

use crate::{Effect, FrameCtx, Next, Rgba, builtin::next_frame, factory::build, limiter::Limiters};

/// One active layer: its effect and the settings that decide how it blends.
struct Slot {
    effect: Box<dyn Effect>,
    opacity: f32,
    brightness: f32,
    blend: BlendMode,
    mask: Option<BTreeSet<KeyId>>,
    /// Reused between renders.
    buf: Vec<Rgba>,
}

/// The effects of one profile on one device. Holds the effects' state (ripples in flight), so
/// keep one per device and make a new one when the profile changes.
pub struct Compositor {
    /// In profile order: `slots[0]` is the top layer.
    slots: Vec<Slot>,
    /// Whether the last render had a layer that reads keys and asked for a timed frame (a fade or ripple in flight).
    reactive_animating: bool,
    /// For a stack with a scene in it, or a plain effect with settings of its own: keeps the keys from strobing, on
    /// the colour that goes out.
    limiters: Option<Limiters>,
}

impl Compositor {
    /// Builds an effect for each active layer (`Layer::is_active`); hidden and fully transparent
    /// layers cost nothing. `layers[0]` is the top layer. Validate the profile first.
    pub fn new(layers: &[Layer]) -> Self {
        Self::with_builder(layers, build)
    }

    fn with_builder(
        layers: &[Layer],
        mut make: impl FnMut(&EffectSpec) -> Box<dyn Effect>,
    ) -> Self {
        // What the plain effects do at their defaults is known not to strobe.
        let limited = layers.iter().any(|l| {
            l.is_active()
                && (matches!(l.effect, EffectSpec::Scene { .. })
                    || l.effect.settings().is_some_and(|s| !s.is_empty()))
        });
        let mut slots: Vec<Slot> = layers
            .iter()
            .filter(|l| l.is_active())
            .map(|l| Slot {
                effect: make(&l.effect),
                opacity: l.opacity,
                brightness: l.brightness,
                blend: l.blend,
                mask: l.mask.clone(),
                buf: Vec::new(),
            })
            .collect();
        // Nothing is below the lowest layer: a mode that needs something there would only turn it black.
        if let Some(lowest) = slots.last_mut() {
            lowest.blend = BlendMode::Blend;
        }
        Self {
            limiters: limited.then(Limiters::default),
            slots,
            reactive_animating: false,
        }
    }

    /// True when a layer reads key events: the daemon registers Raw Input only then.
    pub fn needs_input(&self) -> bool {
        self.slots.iter().any(|s| s.effect.needs_input())
    }

    /// True when the last [`render`](Self::render) had a key-reading layer that wants timed frames (a fade or ripple
    /// in flight), or held a key of such a stack back from flashing. The daemon runs the scene at 60 fps meanwhile,
    /// whatever its cap.
    pub fn reactive_animating(&self) -> bool {
        self.reactive_animating
    }

    /// One frame of `ctx.keys.len()` colors, over opaque black, and when to render again
    /// (the merge of every layer's [`Next`]; no layers: `Static`).
    pub fn render(&mut self, ctx: &FrameCtx) -> (Frame, Next) {
        let mut frame = vec![Rgb::BLACK; ctx.keys.len()];
        let mut next = Next::Static;
        self.reactive_animating = false;
        // The last layer is drawn first.
        for slot in self.slots.iter_mut().rev() {
            slot.buf.clear();
            slot.buf.resize(ctx.keys.len(), Rgba::CLEAR);
            let layer_next = slot.effect.render(ctx, &mut slot.buf);
            self.reactive_animating |=
                slot.effect.needs_input() && matches!(layer_next, Next::At(_));
            next = next.merge(layer_next);
            for ((dst, src), key) in frame.iter_mut().zip(&slot.buf).zip(ctx.keys) {
                if slot.mask.as_ref().is_some_and(|m| !in_set(m, *key)) {
                    continue;
                }
                let alpha = (f32::from(src.a) * slot.opacity).round() as u8;
                // A key without light leaves what is below as it is, except under Reveal, which darkens it.
                if alpha == 0 && slot.blend != BlendMode::Reveal {
                    continue;
                }
                let above = scale(src.rgb, slot.brightness);
                *dst = mix(slot.blend, *dst, above, alpha, slot.opacity);
            }
        }
        if let Some(limiters) = &mut self.limiters
            && limiters.limit(ctx, &mut frame)
        {
            // A held key is let go within a second, also when no effect would draw again.
            next = next.merge(next_frame(ctx.t));
            self.reactive_animating |= self.slots.iter().any(|s| s.effect.needs_input());
        }
        (Frame::from(frame), next)
    }
}

/// `f` on each channel of the two colours.
fn each(below: Rgb, above: Rgb, f: impl Fn(u32, u32) -> u32) -> Rgb {
    let f = |b: u8, c: u8| f(u32::from(b), u32::from(c)) as u8;
    Rgb::new(
        f(below.r, above.r),
        f(below.g, above.g),
        f(below.b, above.b),
    )
}

/// One key: a layer's `above` mixed into what is `below`. `alpha` is the effect's alpha times `opacity`, so
/// `above * alpha` is the light the layer puts on the key. Whole numbers, rounded once.
fn mix(mode: BlendMode, below: Rgb, above: Rgb, alpha: u8, opacity: f32) -> Rgb {
    // 1.0 as the product of two of 255.
    const ONE: u32 = 255 * 255;
    let top = |c: Rgb| u32::from(c.r.max(c.g).max(c.b));
    let alpha = u32::from(alpha);
    // How much of the key the layer lights: its brightest channel times `alpha`, out of `ONE`.
    let lit = top(above) * alpha;
    // `below` gives way where the layer is lit, and `add / ONE` comes in its place.
    let lit_over = |b: u32, add: u32| (b * (ONE - lit) + add + ONE / 2) / ONE;
    let light = |c: u32| (c * alpha + 127) / 255;
    match mode {
        BlendMode::Blend => each(below, above, |b, c| lit_over(b, c * alpha * 255)),
        BlendMode::Cover => each(below, above, |b, c| {
            (b * (255 - alpha) + c * alpha + 127) / 255
        }),
        BlendMode::Add => each(below, above, |b, c| (b + light(c)).min(255)),
        BlendMode::Brightest => each(below, above, |b, c| b.max(light(c))),
        // The layer's hue at the brightness of `below`: `c / top(above) * top(below)`, the division cancelled.
        BlendMode::Tint => {
            let level = top(below);
            each(below, above, |b, c| lit_over(b, c * alpha * level))
        }
        BlendMode::Reveal => {
            let opacity = (255.0 * opacity).round() as u32;
            let keep = ONE - 255 * opacity + lit;
            each(below, above, |b, _| (b * keep + ONE / 2) / ONE)
        }
        BlendMode::CutOut => each(below, above, |b, _| lit_over(b, 0)),
        BlendMode::Contrast => each(below, above, |b, c| {
            ((b * 255).abs_diff(c * alpha) + 127) / 255
        }),
    }
}

pub(crate) fn scale(c: Rgb, factor: f32) -> Rgb {
    let s = |v: u8| (f32::from(v) * factor).round() as u8;
    Rgb::new(s(c.r), s(c.g), s(c.b))
}

/// Scales every color by `factor` (clamped to 0.0..=1.0). The engine applies profile brightness
/// times global brightness to the frame it sends to a keyboard.
pub fn scale_brightness(frame: &mut Frame, factor: f32) {
    let factor = factor.clamp(0.0, 1.0);
    for c in frame.as_mut_slice() {
        *c = scale(*c, factor);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use led_core::{Direction, EffectKind, KeyEvent, KeyState, Layout};

    use super::*;
    use crate::KeyGrid;

    const RED: Rgb = Rgb::new(255, 0, 0);
    const BLUE: Rgb = Rgb::new(0, 0, 255);

    /// Draws one color on every key and returns a fixed `Next`.
    struct Probe {
        px: Rgba,
        next: Next,
        input: bool,
    }

    impl Probe {
        fn solid(rgb: Rgb) -> Self {
            Self::new(Rgba::opaque(rgb), Next::Static)
        }

        fn new(px: Rgba, next: Next) -> Self {
            Self {
                px,
                next,
                input: false,
            }
        }
    }

    impl Effect for Probe {
        fn render(&mut self, _ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
            out.fill(self.px);
            self.next
        }

        fn needs_input(&self) -> bool {
            self.input
        }
    }

    /// A compositor whose active layers use `probes` in order (top first).
    fn comp(layers: &[Layer], probes: Vec<Probe>) -> Compositor {
        let mut probes = probes.into_iter();
        Compositor::with_builder(layers, |_| {
            Box::new(probes.next().expect("one probe per active layer"))
        })
    }

    fn layer(opacity: f32) -> Layer {
        Layer {
            opacity,
            ..Layer::new(EffectSpec::default_for(EffectKind::Static))
        }
    }

    fn render(c: &mut Compositor, grid: &KeyGrid) -> (Frame, Next) {
        c.render(&grid.ctx(Duration::from_secs(1), Duration::from_millis(16), &[]))
    }

    fn grid() -> KeyGrid {
        KeyGrid::from_layout(&Layout::generic_grid(1, 4))
    }

    #[test]
    fn no_layers_is_black_and_static() {
        let (frame, next) = render(&mut Compositor::new(&[]), &grid());
        assert_eq!(frame.len(), 4);
        assert!(frame.iter().all(|c| *c == Rgb::BLACK));
        assert_eq!(next, Next::Static);
    }

    #[test]
    fn a_static_layer_covers_the_board() {
        let layers = [Layer::new(EffectSpec::Static {
            colors: vec![RED],
            direction: Direction::Right,
            settings: Default::default(),
        })];
        let (frame, next) = render(&mut Compositor::new(&layers), &grid());
        assert!(frame.iter().all(|c| *c == RED));
        assert_eq!(next, Next::Static);
    }

    #[test]
    fn the_first_layer_is_on_top() {
        let layers = [layer(1.0), layer(1.0)];
        let mut c = comp(&layers, vec![Probe::solid(RED), Probe::solid(BLUE)]);
        assert!(render(&mut c, &grid()).0.iter().all(|c| *c == RED));
    }

    #[test]
    fn opacity_mixes_over_what_is_below() {
        let layers = [layer(0.5), layer(1.0)];
        let mut c = comp(&layers, vec![Probe::solid(RED), Probe::solid(BLUE)]);
        let (frame, _) = render(&mut c, &grid());
        // alpha = round(255 * 0.5) = 128: 255 * 128/255 and 255 * 127/255.
        assert_eq!(frame[0], Rgb::new(128, 0, 127));
    }

    #[test]
    fn opacity_zero_skips_the_layer_and_full_opacity_is_exact() {
        let layers = [layer(0.0), layer(1.0)];
        let mut c = comp(&layers, vec![Probe::solid(BLUE)]);
        assert!(render(&mut c, &grid()).0.iter().all(|c| *c == BLUE));
        assert!(!c.needs_input());
    }

    #[test]
    fn transparent_pixels_let_lower_layers_show() {
        let layers = [layer(1.0), layer(1.0)];
        let half = Probe::new(Rgba::new(RED, 128), Next::Static);
        let clear = Probe::new(Rgba::CLEAR, Next::Static);
        let mut c = comp(&layers, vec![clear, Probe::solid(BLUE)]);
        assert!(render(&mut c, &grid()).0.iter().all(|c| *c == BLUE));
        let mut c = comp(&layers, vec![half, Probe::solid(BLUE)]);
        // Layer alpha 128 times opacity 1.0.
        assert_eq!(render(&mut c, &grid()).0[0], Rgb::new(128, 0, 127));
    }

    #[test]
    fn layer_alpha_and_opacity_multiply() {
        let layers = [layer(0.5), layer(1.0)];
        let top = Probe::new(Rgba::new(RED, 128), Next::Static);
        let mut c = comp(&layers, vec![top, Probe::solid(Rgb::BLACK)]);
        // 128 * 0.5 = 64: 255 * 64 / 255.
        assert_eq!(render(&mut c, &grid()).0[0], Rgb::new(64, 0, 0));
    }

    #[test]
    fn a_mask_limits_the_layer_to_its_keys() {
        let mut top = layer(1.0);
        top.mask = Some([KeyId::Grid(1), KeyId::Grid(3), KeyId::KeyA].into());
        let layers = [top, layer(1.0)];
        let mut c = comp(&layers, vec![Probe::solid(RED), Probe::solid(BLUE)]);
        let (frame, _) = render(&mut c, &grid());
        assert_eq!(frame.to_vec(), [BLUE, RED, BLUE, RED]);

        let mut nowhere = layer(1.0);
        nowhere.mask = Some(BTreeSet::new());
        let mut c = comp(
            &[nowhere, layer(1.0)],
            vec![Probe::solid(RED), Probe::solid(BLUE)],
        );
        assert!(render(&mut c, &grid()).0.iter().all(|c| *c == BLUE));
    }

    #[test]
    fn a_mask_on_space_covers_the_bar_by_any_segment() {
        let bar = |segmented| crate::testing::bar_grid(segmented);
        let render_with = |mask: &[KeyId], segmented| {
            let mut top = layer(1.0);
            top.mask = Some(mask.iter().copied().collect());
            let mut c = comp(
                &[top, layer(1.0)],
                vec![Probe::solid(RED), Probe::solid(BLUE)],
            );
            c.render(&bar(segmented).ctx(Duration::ZERO, Duration::ZERO, &[]))
                .0
                .to_vec()
        };
        // An old mask `Space` covers all 5 slots; `KeyA` is outside it.
        assert_eq!(
            render_with(&[KeyId::Space], true),
            [BLUE, RED, RED, RED, RED, RED]
        );
        // Segments cover their own slots.
        assert_eq!(
            render_with(&[KeyId::SpaceLed(2), KeyId::SpaceLed(3)], true),
            [BLUE, BLUE, RED, RED, BLUE, BLUE]
        );
        // One LED: covered when any segment is.
        assert_eq!(render_with(&[KeyId::SpaceLed(4)], false), [BLUE, RED]);
        assert_eq!(render_with(&[KeyId::KeyA], false), [RED, BLUE]);
    }

    #[test]
    fn layer_brightness_scales_before_blending() {
        let mut top = layer(1.0);
        top.brightness = 0.5;
        let mut c = comp(&[top], vec![Probe::solid(Rgb::new(200, 100, 0))]);
        assert_eq!(render(&mut c, &grid()).0[0], Rgb::new(100, 50, 0));
    }

    /// What a key shows with `top` (colour, alpha) in `mode` at `opacity` over an opaque `below`.
    fn mixed(mode: BlendMode, below: Rgb, top: Rgba, opacity: f32) -> Rgb {
        let layers = [
            Layer {
                blend: mode,
                ..layer(opacity)
            },
            layer(1.0),
        ];
        let probes = vec![Probe::new(top, Next::Static), Probe::solid(below)];
        render(&mut comp(&layers, probes), &grid()).0[0]
    }

    const BELOW: Rgb = Rgb::new(200, 100, 40);

    /// For each mode: an unlit, a half lit and a fully lit key, then the lit one at opacity 0.5 and at alpha 128.
    #[test]
    fn every_mode_has_its_exact_values() {
        use BlendMode::*;
        let rgb = |v: [u8; 3]| Rgb::new(v[0], v[1], v[2]);
        let unlit = Rgb::BLACK;
        let half = Rgb::new(0, 0, 128);
        let full = Rgb::new(0, 255, 51);
        #[rustfmt::skip]
        let table = [
            // mode,    unlit,          half,            full,          opacity 0.5,     alpha 128
            (Blend,     [200, 100, 40], [100, 50, 148],  [0, 255, 51],  [100, 178, 46],  [100, 178, 46]),
            (Cover,     [0, 0, 0],      [0, 0, 128],     [0, 255, 51],  [100, 178, 46],  [100, 178, 46]),
            (Add,       [200, 100, 40], [200, 100, 168], [200, 255, 91],[200, 228, 66],  [200, 228, 66]),
            (Brightest, [200, 100, 40], [200, 100, 128], [200, 255, 51],[200, 128, 40],  [200, 128, 40]),
            (Tint,      [200, 100, 40], [100, 50, 120],  [0, 200, 40],  [100, 150, 40],  [100, 150, 40]),
            (Reveal,    [0, 0, 0],      [100, 50, 20],   [200, 100, 40],[200, 100, 40],  [100, 50, 20]),
            (CutOut,    [200, 100, 40], [100, 50, 20],   [0, 0, 0],     [100, 50, 20],   [100, 50, 20]),
            (Contrast,  [200, 100, 40], [200, 100, 88],  [200, 155, 11],[200, 28, 14],   [200, 28, 14]),
        ];
        assert_eq!(table.map(|row| row.0), BlendMode::ALL);
        for (mode, a, b, c, d, e) in table {
            let of = |top, opacity| mixed(mode, BELOW, top, opacity);
            let got = [
                of(Rgba::opaque(unlit), 1.0),
                of(Rgba::opaque(half), 1.0),
                of(Rgba::opaque(full), 1.0),
                of(Rgba::opaque(full), 0.5),
                of(Rgba::new(full, 128), 1.0),
            ];
            assert_eq!(got, [a, b, c, d, e].map(rgb), "{mode:?}");
            // A key the effect leaves clear is an unlit one, and so is any key under a mask that misses it.
            let clear = of(Rgba::CLEAR, 1.0);
            let expected = if mode == Reveal { unlit } else { BELOW };
            assert_eq!(clear, expected, "{mode:?} clear");
        }
        // Reveal at half opacity takes half of the way to the dark.
        assert_eq!(
            mixed(Reveal, BELOW, Rgba::CLEAR, 0.5),
            Rgb::new(100, 50, 20)
        );
    }

    #[test]
    fn keys_outside_the_mask_are_left_alone_in_every_mode() {
        for mode in BlendMode::ALL {
            let mut top = layer(1.0);
            top.blend = mode;
            top.mask = Some([KeyId::Grid(1)].into());
            let probes = vec![Probe::solid(Rgb::WHITE), Probe::solid(BELOW)];
            let (frame, _) = render(&mut comp(&[top, layer(1.0)], probes), &grid());
            assert_eq!([frame[0], frame[2], frame[3]], [BELOW; 3], "{mode:?}");
        }
    }

    #[test]
    fn the_lowest_active_layer_ignores_its_mode() {
        for mode in BlendMode::ALL {
            let lowest = Layer {
                blend: mode,
                ..layer(1.0)
            };
            let hidden = Layer {
                enabled: false,
                ..layer(1.0)
            };
            let layers = [lowest, hidden];
            let mut c = comp(&layers, vec![Probe::solid(BELOW)]);
            assert_eq!(render(&mut c, &grid()).0[0], BELOW, "{mode:?}");
        }
    }

    #[test]
    fn three_layers_mix_down_in_order() {
        let layers = [
            Layer {
                blend: BlendMode::CutOut,
                ..layer(1.0)
            },
            Layer {
                blend: BlendMode::Add,
                ..layer(1.0)
            },
            layer(1.0),
        ];
        let probes = vec![
            Probe::solid(Rgb::new(128, 0, 0)),
            Probe::solid(Rgb::new(100, 100, 0)),
            Probe::solid(BELOW),
        ];
        // Add first: (255, 200, 40), then CutOut takes 128/255 of it away.
        let (frame, _) = render(&mut comp(&layers, probes), &grid());
        assert_eq!(frame[0], Rgb::new(127, 100, 20));
    }

    /// A scene that draws opaque black on its dark keys must not hide the Wave under it.
    #[test]
    fn a_dark_key_of_an_opaque_scene_shows_the_wave_below() {
        let galaxy = Layer::new(EffectSpec::default_for(EffectKind::Scene(
            led_core::Scene::Galaxy,
        )));
        let wave = Layer::new(EffectSpec::default_for(EffectKind::Wave));
        let grid = KeyGrid::from_layout(&Layout::generic_grid(6, 21));
        let frame = |layers: &[Layer]| render(&mut Compositor::new(layers), &grid).0.to_vec();
        let top = frame(std::slice::from_ref(&galaxy));
        let below = frame(std::slice::from_ref(&wave));
        let both = frame(&[galaxy.clone(), wave.clone()]);
        let mut dark = 0;
        for ((top, below), both) in top.iter().zip(&below).zip(&both) {
            if *top == Rgb::BLACK {
                assert_eq!(both, below);
                dark += 1;
            }
        }
        assert!(dark > 0, "Galaxy has black keys");
        let covering = Layer {
            blend: BlendMode::Cover,
            ..galaxy
        };
        assert_eq!(frame(&[covering, wave]), top);
    }

    #[test]
    fn hidden_layers_are_not_built() {
        let mut hidden = layer(1.0);
        hidden.enabled = false;
        let mut built = 0;
        let c = Compositor::with_builder(&[hidden, layer(1.0)], |_| {
            built += 1;
            Box::new(Probe::solid(RED))
        });
        assert_eq!(built, 1);
        assert_eq!(c.slots.len(), 1);
    }

    #[test]
    fn next_is_the_merge_of_all_layers() {
        let at = |ms| Next::At(Duration::from_millis(ms));
        let next_of = |nexts: &[Next]| {
            let layers = vec![layer(1.0); nexts.len()];
            let probes = nexts.iter().map(|n| Probe::new(Rgba::CLEAR, *n)).collect();
            render(&mut comp(&layers, probes), &grid()).1
        };
        assert_eq!(next_of(&[Next::Static, Next::Static]), Next::Static);
        assert_eq!(next_of(&[Next::Static, Next::OnInput]), Next::OnInput);
        assert_eq!(next_of(&[Next::OnInput, at(40), Next::Static]), at(40));
        assert_eq!(next_of(&[at(50), at(20), at(30)]), at(20));
        // A masked or fully covered layer still counts: it keeps its own state.
        assert_eq!(next_of(&[Next::Static]), Next::Static);
    }

    #[test]
    fn needs_input_follows_active_reactive_layers() {
        let layers = [layer(1.0), layer(1.0)];
        let listening = Probe {
            input: true,
            ..Probe::solid(RED)
        };
        assert!(comp(&layers, vec![Probe::solid(BLUE), listening]).needs_input());
        assert!(!comp(&layers, vec![Probe::solid(BLUE), Probe::solid(RED)]).needs_input());
        // Through the real factory.
        let reactive = [Layer::new(EffectSpec::default_for(EffectKind::Ripple))];
        assert!(Compositor::new(&reactive).needs_input());
        let mut hidden = reactive[0].clone();
        hidden.enabled = false;
        assert!(!Compositor::new(&[hidden]).needs_input());
    }

    #[test]
    fn the_limiter_watches_scenes_and_plain_effects_with_settings() {
        let wave = Layer::new(EffectSpec::default_for(EffectKind::Wave));
        assert!(
            Compositor::new(std::slice::from_ref(&wave))
                .limiters
                .is_none()
        );
        let mut set = wave;
        *set.effect.settings_mut().unwrap() = serde_json::from_str(r#"{"dark":20}"#).unwrap();
        assert!(Compositor::new(&[set.clone()]).limiters.is_some());
        set.enabled = false;
        assert!(Compositor::new(&[set]).limiters.is_none());
    }

    #[test]
    fn only_a_key_reading_layer_with_a_timer_is_a_reactive_animation() {
        let at = Next::At(Duration::from_secs(2));
        let layers = [layer(1.0), layer(1.0)];
        let probe = |input, next| Probe {
            input,
            ..Probe::new(Rgba::CLEAR, next)
        };
        let animating = |top: Probe, bottom: Probe| {
            let mut c = comp(&layers, vec![top, bottom]);
            assert!(!c.reactive_animating(), "nothing rendered yet");
            render(&mut c, &grid());
            c.reactive_animating()
        };
        assert!(animating(probe(true, at), probe(false, Next::Static)));
        assert!(animating(probe(false, at), probe(true, at)));
        assert!(
            !animating(probe(false, at), probe(false, Next::Static)),
            "a wave is not reactive"
        );
        assert!(
            !animating(probe(true, Next::OnInput), probe(false, at)),
            "an idle or held reactive layer has no timer"
        );
    }

    #[test]
    fn a_real_fade_animates_until_it_is_gone_and_the_compositor_forgets_it() {
        let mut c = Compositor::new(&[Layer::new(EffectSpec::default_for(EffectKind::Fade))]);
        let g = grid();
        let event = |state| KeyEvent {
            key: KeyId::Grid(0),
            state,
            t: Duration::from_secs(1),
        };
        let tap = [event(KeyState::Down), event(KeyState::Up)];
        c.render(&g.ctx(Duration::from_secs(1), Duration::from_millis(16), &tap));
        assert!(c.reactive_animating(), "the key is fading");
        // The fade lasts about 1.1 s: two seconds on, nothing moves, and the flag is not left over from before.
        let (_, next) = c.render(&g.ctx(Duration::from_secs(3), Duration::from_secs(2), &[]));
        assert_eq!(next, Next::OnInput);
        assert!(!c.reactive_animating());
    }

    #[test]
    fn frame_length_follows_the_layout() {
        let big = KeyGrid::from_layout(&Layout::generic_grid(6, 21));
        let mut c = Compositor::new(&[Layer::new(EffectSpec::Static {
            colors: vec![RED],
            direction: Direction::Right,
            settings: Default::default(),
        })]);
        assert_eq!(render(&mut c, &big).0.len(), 126);
        assert_eq!(
            render(&mut c, &grid()).0.len(),
            4,
            "the same compositor serves another layout"
        );
    }

    #[test]
    fn scale_brightness_rounds_and_clamps() {
        let mut f = Frame::from(vec![Rgb::new(255, 100, 1), Rgb::WHITE]);
        scale_brightness(&mut f, 0.5);
        assert_eq!(f.to_vec(), [Rgb::new(128, 50, 1), Rgb::new(128, 128, 128)]);
        scale_brightness(&mut f, 7.0);
        assert_eq!(f[0], Rgb::new(128, 50, 1), "above 1.0 is 1.0");
        scale_brightness(&mut f, -1.0);
        assert!(f.iter().all(|c| *c == Rgb::BLACK));
    }
}
