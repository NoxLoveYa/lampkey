//! Small keyboard pictures drawn from the real effect code: the add-layer gallery's thumbnails and the Profiles
//! screen's mini keyboards. A picture is a still frame (cheap: drawn once) or a [`Player`] stepped by a timer
//! while someone looks at it (the hovered gallery tile, the Profiles detail).

use std::time::Duration;

use effects::{Compositor, KeyGrid};
use led_core::{EffectKind, EffectSpec, KeyEvent, KeyId, KeyState, Layer, Layout, Rgb};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// The instant a still picture shows: Breathing near its peak, a ripple mid-spread.
pub const STILL: Duration = Duration::from_millis(1100);
/// A played picture loops after this long.
const CYCLE: Duration = Duration::from_secs(3);
/// The plate behind the keys and the face of a key that is off.
const PLATE: [u8; 3] = [10, 12, 18];
const KEY_OFF: [u8; 3] = [24, 27, 35];

/// Colors of the gallery tiles' demo layers (the mockup's tile colors).
pub const DEMO_STATIC: Rgb = Rgb::new(0x35, 0xC4, 0xF0);
pub const DEMO_BREATHING: Rgb = Rgb::new(0x2F, 0x6B, 0xFF);
pub const DEMO_RIPPLE: Rgb = Rgb::new(0xFF, 0x8A, 0x3D);
pub const DEMO_FADE: Rgb = Rgb::new(0x3D, 0xD5, 0x98);

/// The keys of the Per-key paint tile: WASD white, Esc and F1 to F4 red, 1 to 5 yellow. A layout without a key
/// simply doesn't show it.
const PAINT_DEMO: [(KeyId, Rgb); 14] = {
    const RED: Rgb = Rgb::new(255, 59, 59);
    const YELLOW: Rgb = Rgb::new(255, 210, 63);
    [
        (KeyId::KeyW, Rgb::WHITE),
        (KeyId::KeyA, Rgb::WHITE),
        (KeyId::KeyS, Rgb::WHITE),
        (KeyId::KeyD, Rgb::WHITE),
        (KeyId::Escape, RED),
        (KeyId::F1, RED),
        (KeyId::F2, RED),
        (KeyId::F3, RED),
        (KeyId::F4, RED),
        (KeyId::Digit1, YELLOW),
        (KeyId::Digit2, YELLOW),
        (KeyId::Digit3, YELLOW),
        (KeyId::Digit4, YELLOW),
        (KeyId::Digit5, YELLOW),
    ]
};

/// A layer of `kind` as its gallery tile shows it: the demo color, and a few painted keys for Paint. New layers
/// start from this too, so the layer is what the tile promised.
pub fn demo_layer(kind: EffectKind) -> Layer {
    let spec = match kind {
        EffectKind::Static => EffectSpec::solid(DEMO_STATIC),
        EffectKind::Breathing => EffectSpec::Breathing {
            colors: vec![DEMO_BREATHING],
            speed: 1.0,
        },
        EffectKind::Ripple => EffectSpec::Ripple {
            colors: vec![DEMO_RIPPLE],
            speed: 1.0,
        },
        EffectKind::Fade => EffectSpec::Fade {
            colors: vec![DEMO_FADE],
            speed: 1.0,
        },
        EffectKind::Paint => EffectSpec::Paint {
            keys: PAINT_DEMO
                .iter()
                .map(|&(key, color)| (key, color))
                .collect(),
        },
        other => EffectSpec::default_for(other),
    };
    Layer::new(spec)
}

/// The key closest to `at`, given as fractions of the layout's width and height.
fn key_near(layout: &Layout, at: [f32; 2]) -> Option<KeyId> {
    let [w, h] = layout.size;
    let (x, y) = (at[0] * w, at[1] * h);
    layout
        .keys
        .iter()
        .min_by(|a, b| {
            let d = |k: &led_core::KeyDef| {
                let [kx, ky, kw, kh] = k.rect;
                (kx + kw / 2.0 - x).hypot(ky + kh / 2.0 - y)
            };
            d(a).total_cmp(&d(b))
        })
        .map(|k| k.id)
}

/// The presses a reactive effect is shown with: `(key, down at, up at)` inside one cycle.
fn script(layout: &Layout) -> Vec<KeyEvent> {
    let presses = [
        ([0.30, 0.45], 0.55, 0.70),
        ([0.65, 0.60], 0.85, 0.95),
        ([0.50, 0.30], 1.00, 1.06),
    ];
    let mut out = Vec::new();
    for (at, down, up) in presses {
        let Some(key) = key_near(layout, at) else {
            continue;
        };
        for (state, t) in [(KeyState::Down, down), (KeyState::Up, up)] {
            out.push(KeyEvent {
                key,
                state,
                t: Duration::from_secs_f32(t),
            });
        }
    }
    out.sort_by_key(|e| e.t);
    out
}

/// One stack of layers on one layout, rendered at the times it is asked for. Reactive layers see a short script of
/// key presses; nothing here reads the real keyboard.
pub struct Player {
    layers: Vec<Layer>,
    grid: KeyGrid,
    script: Vec<KeyEvent>,
    comp: Compositor,
    /// Cycle time of the last render.
    last: Option<Duration>,
}

impl Player {
    pub fn new(layout: &Layout, layers: &[Layer]) -> Self {
        Self {
            layers: layers.to_vec(),
            grid: KeyGrid::from_layout(layout),
            script: script(layout),
            comp: Compositor::new(layers),
            last: None,
        }
    }

    /// The key colors at `t` (time since the start; the picture loops every few seconds). Times must not go back
    /// except by the loop.
    pub fn colors_at(&mut self, t: Duration) -> Vec<Rgb> {
        let cycle = Duration::from_nanos((t.as_nanos() % CYCLE.as_nanos()) as u64);
        let since = match self.last {
            Some(last) if last <= cycle => last,
            Some(_) => {
                // The loop wrapped: ripples in flight belong to the last pass.
                self.comp = Compositor::new(&self.layers);
                Duration::ZERO
            }
            None => Duration::ZERO,
        };
        let input: Vec<KeyEvent> = self
            .script
            .iter()
            .filter(|e| since < e.t && e.t <= cycle)
            .copied()
            .collect();
        let ctx = self.grid.ctx(cycle, cycle.saturating_sub(since), &input);
        let (frame, _) = self.comp.render(&ctx);
        self.last = Some(cycle);
        frame.iter().copied().collect()
    }
}

/// True when a picture of `layers` changes over time: an enabled layer that is neither a plain color nor paint.
/// A profile of plain colors and paint is a still, so nothing needs to redraw it.
pub fn moves(layers: &[Layer]) -> bool {
    layers
        .iter()
        .any(|l| l.enabled && !matches!(l.effect.kind(), EffectKind::Static | EffectKind::Paint))
}

/// The still picture of `layers`.
pub fn still(layout: &Layout, layers: &[Layer]) -> Vec<Rgb> {
    Player::new(layout, layers).colors_at(STILL)
}

/// A profile whose layers are not loaded yet: its color strip spread left to right over the keys. Off when empty.
pub fn strip(layout: &Layout, colors: &[Rgb]) -> Vec<Rgb> {
    let [lw, _] = layout.size;
    layout
        .keys
        .iter()
        .map(|key| {
            if colors.is_empty() || lw <= 0.0 {
                return Rgb::BLACK;
            }
            let at = ((key.rect[0] + key.rect[2] / 2.0) / lw).clamp(0.0, 0.999);
            colors[(at * colors.len() as f32) as usize]
        })
        .collect()
}

/// Draws the keys of `layout` in `colors` on a dark plate, `width` x `height` pixels, as one Slint image.
pub fn draw(layout: &Layout, colors: &[Rgb], width: u32, height: u32) -> Image {
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
    paint(buffer.make_mut_bytes(), layout, colors, width, height);
    Image::from_rgba8(buffer)
}

/// The pixels of [`draw`], RGBA, row by row.
fn paint(out: &mut [u8], layout: &Layout, colors: &[Rgb], width: u32, height: u32) {
    for px in out.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[PLATE[0], PLATE[1], PLATE[2], 255]);
    }
    let [lw, lh] = layout.size;
    if lw <= 0.0 || lh <= 0.0 {
        return;
    }
    let margin = (width.min(height) as f32 * 0.08).max(2.0);
    let unit = ((width as f32 - 2.0 * margin) / lw).min((height as f32 - 2.0 * margin) / lh);
    let ox = (width as f32 - lw * unit) / 2.0;
    let oy = (height as f32 - lh * unit) / 2.0;
    let gap = (unit * 0.08).max(1.0);
    for (key, color) in layout.keys.iter().zip(colors) {
        let [x, y, w, h] = key.rect;
        let x0 = (ox + x * unit + gap / 2.0).round().max(0.0) as u32;
        let y0 = (oy + y * unit + gap / 2.0).round().max(0.0) as u32;
        let x1 = ((ox + (x + w) * unit - gap / 2.0).round().max(0.0) as u32).min(width);
        let y1 = ((oy + (y + h) * unit - gap / 2.0).round().max(0.0) as u32).min(height);
        let rgb = if *color == Rgb::BLACK {
            KEY_OFF
        } else {
            [color.r, color.g, color.b]
        };
        let round = x1.saturating_sub(x0).min(y1.saturating_sub(y0)) >= 6;
        for py in y0..y1 {
            for px in x0..x1 {
                // Rounded corners, one pixel deep.
                let corner = (px == x0 || px + 1 == x1) && (py == y0 || py + 1 == y1);
                if round && corner {
                    continue;
                }
                let at = ((py * width + px) * 4) as usize;
                out[at..at + 3].copy_from_slice(&rgb);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    fn layout() -> Layout {
        sample::ansi_60(false)
    }

    fn lit(colors: &[Rgb]) -> usize {
        colors.iter().filter(|c| **c != Rgb::BLACK).count()
    }

    #[test]
    fn a_static_still_is_one_color_on_every_key() {
        let layout = layout();
        let colors = still(&layout, &[demo_layer(EffectKind::Static)]);
        assert_eq!(colors.len(), layout.keys.len());
        assert!(colors.iter().all(|c| *c == DEMO_STATIC));
    }

    #[test]
    fn breathing_is_near_its_peak_in_the_still() {
        let colors = still(&layout(), &[demo_layer(EffectKind::Breathing)]);
        assert!(colors[0].b > 200, "{:?}", colors[0]);
    }

    #[test]
    fn a_paint_still_lights_only_its_keys() {
        let layout = layout();
        let colors = still(&layout, &[demo_layer(EffectKind::Paint)]);
        let drawn = PAINT_DEMO
            .iter()
            .filter(|(key, _)| layout.index_of(*key).is_some())
            .count();
        assert!(drawn >= 9, "WASD and 1 to 5 are on the sample layout");
        assert_eq!(lit(&colors), drawn);
    }

    #[test]
    fn reactive_stills_are_mid_effect_not_empty_and_not_full() {
        let layout = layout();
        for kind in [EffectKind::Ripple, EffectKind::Fade] {
            let colors = still(&layout, &[demo_layer(kind)]);
            let n = lit(&colors);
            assert!(
                n > 0 && n < colors.len(),
                "{kind:?}: {n} of {}",
                colors.len()
            );
        }
    }

    #[test]
    fn only_animated_or_reactive_layers_make_a_picture_move() {
        let mut off = demo_layer(EffectKind::Wave);
        off.enabled = false;
        assert!(!moves(&[]));
        assert!(!moves(&[
            demo_layer(EffectKind::Static),
            demo_layer(EffectKind::Paint),
            off
        ]));
        for kind in [
            EffectKind::Breathing,
            EffectKind::Wave,
            EffectKind::Spectrum,
            EffectKind::Ripple,
            EffectKind::Fade,
        ] {
            assert!(moves(&[demo_layer(EffectKind::Static), demo_layer(kind)]));
        }
    }

    #[test]
    fn the_player_loops_and_each_pass_is_the_same() {
        let layout = layout();
        let layers = [demo_layer(EffectKind::Ripple)];
        let direct = still(&layout, &layers);
        // Step a whole pass and a bit of the next at 33 ms, then land exactly one cycle after STILL.
        let mut p = Player::new(&layout, &layers);
        let mut t = Duration::ZERO;
        while t + Duration::from_millis(33) < CYCLE + STILL {
            t += Duration::from_millis(33);
            p.colors_at(t);
        }
        assert_eq!(p.colors_at(CYCLE + STILL), direct, "every pass is the same");
        assert!(lit(&direct) > 0);
    }

    #[test]
    fn a_strip_runs_left_to_right_and_no_colors_means_dark() {
        let layout = layout();
        let (a, b) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        let colors = strip(&layout, &[a, b]);
        assert_eq!(colors.len(), layout.keys.len());
        let first = layout.keys.iter().position(|k| k.rect[0] == 0.0).unwrap();
        let last = layout
            .keys
            .iter()
            .enumerate()
            .max_by(|x, y| x.1.rect[0].total_cmp(&y.1.rect[0]))
            .unwrap()
            .0;
        assert_eq!((colors[first], colors[last]), (a, b));
        assert!(strip(&layout, &[]).iter().all(|c| *c == Rgb::BLACK));
    }

    #[test]
    fn drawing_fills_the_plate_and_the_keys() {
        let layout = layout();
        let colors = vec![Rgb::new(200, 0, 0); layout.keys.len()];
        let (w, h) = (152u32, 56u32);
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        paint(&mut bytes, &layout, &colors, w, h);
        assert_eq!(
            &bytes[..4],
            &[PLATE[0], PLATE[1], PLATE[2], 255],
            "plate in the corner"
        );
        let reds = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[..3] == [200, 0, 0])
            .count();
        assert!(reds > 1500, "{reds} key pixels");
        assert!(bytes.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        // Off keys are visible against the plate.
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        paint(
            &mut bytes,
            &layout,
            &vec![Rgb::BLACK; layout.keys.len()],
            w,
            h,
        );
        assert!(bytes.as_chunks::<4>().0.iter().any(|p| p[..3] == KEY_OFF));
    }
}
