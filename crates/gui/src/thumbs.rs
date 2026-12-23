//! The key colors of a picture of some layers, from the real effect code: a still frame, or a [`Player`] stepped
//! through time.

use std::time::Duration;

use effects::{Compositor, KeyGrid};
use led_core::{EffectKind, EffectSpec, KeyEvent, KeyId, KeyState, Layer, Layout, Rgb};

/// The instant a still picture shows: Breathing near its peak, a ripple mid-spread.
pub const STILL: Duration = Duration::from_millis(1100);
/// A played picture loops after this long.
const CYCLE: Duration = Duration::from_secs(3);
/// Where each pass after the first begins.
const LOOP_FROM: Duration = Duration::from_millis(500);
/// The same for a picture that answers to keys: two are down by then, so it is never without an answer.
const TYPING_FROM: Duration = Duration::from_millis(900);
/// A key of the script is drawn pressed for this long: a real tap is over before anyone sees it.
const HELD: Duration = Duration::from_millis(350);

/// Colors of the demo layers: what the effect cards show.
pub const DEMO_STATIC: Rgb = Rgb::new(0x35, 0xC4, 0xF0);
pub const DEMO_BREATHING: Rgb = Rgb::new(0x2F, 0x6B, 0xFF);
pub const DEMO_RIPPLE: Rgb = Rgb::new(0xFF, 0x8A, 0x3D);
pub const DEMO_FADE: Rgb = Rgb::new(0x3D, 0xD5, 0x98);

/// The keys of the Per-key paint card: WASD white, Esc and F1 to F4 red, 1 to 5 yellow. A layout without a key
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

/// A layer of `kind` as its effect card shows it: the demo color, and a few painted keys for Paint. New layers
/// start from this too, so the layer is what the card promised.
pub fn demo_layer(kind: EffectKind) -> Layer {
    let spec = match kind {
        EffectKind::Static => EffectSpec::solid(DEMO_STATIC),
        EffectKind::Breathing => EffectSpec::Breathing {
            colors: vec![DEMO_BREATHING],
            speed: 1.0,
            settings: Default::default(),
        },
        EffectKind::Ripple => EffectSpec::Ripple {
            colors: vec![DEMO_RIPPLE],
            speed: 1.0,
            settings: Default::default(),
        },
        EffectKind::Fade => EffectSpec::Fade {
            colors: vec![DEMO_FADE],
            speed: 1.0,
            settings: Default::default(),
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
    /// Where each pass after the first begins.
    from: Duration,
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
            from: loop_from(layers),
            last: None,
        }
    }

    /// The key colors at `t` (time since the start; the picture loops every few seconds). Times must not go back
    /// except by the loop.
    pub fn colors_at(&mut self, t: Duration) -> Vec<Rgb> {
        let cycle = cycle(t, self.from);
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

    /// The keys that are drawn pressed at `t`: none when no layer answers to them.
    pub fn pressed(&self, t: Duration) -> Vec<KeyId> {
        if !typing(&self.layers) {
            return Vec::new();
        }
        let now = cycle(t, TYPING_FROM);
        self.script
            .iter()
            .filter(|e| e.state == KeyState::Down && (e.t..e.t + HELD).contains(&now))
            .map(|e| e.key.base())
            .collect()
    }
}

fn typing(layers: &[Layer]) -> bool {
    layers.iter().any(|l| l.enabled && l.needs_input())
}

fn loop_from(layers: &[Layer]) -> Duration {
    if typing(layers) {
        TYPING_FROM
    } else {
        LOOP_FROM
    }
}

/// Where `t` is in the loop of a picture whose later passes begin at `from`.
fn cycle(t: Duration, from: Duration) -> Duration {
    if t < CYCLE {
        return t;
    }
    let past = (t - from).as_nanos() % (CYCLE - from).as_nanos();
    from + Duration::from_nanos(past as u64)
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
    fn a_key_is_pressed_where_a_layer_answers_to_it() {
        let layout = layout();
        let ripple = [
            demo_layer(EffectKind::Ripple),
            demo_layer(EffectKind::Static),
        ];
        assert_eq!(
            Player::new(&layout, &ripple).pressed(STILL).len(),
            2,
            "also in the still"
        );
        assert_eq!(
            Player::new(&layout, &ripple)
                .pressed(STILL + CYCLE - TYPING_FROM)
                .len(),
            2
        );
        assert!(
            Player::new(&layout, &ripple)
                .pressed(Duration::from_secs(2))
                .is_empty()
        );
        assert!(
            Player::new(&layout, &[demo_layer(EffectKind::Wave)])
                .pressed(STILL)
                .is_empty()
        );
        let mut off = ripple;
        off[0].enabled = false;
        assert!(Player::new(&layout, &off).pressed(STILL).is_empty());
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
        // Step a whole pass and a bit of the next at 33 ms, then land exactly one pass after STILL.
        let again = CYCLE + STILL - TYPING_FROM;
        let mut p = Player::new(&layout, &layers);
        let mut t = Duration::ZERO;
        while t + Duration::from_millis(33) < again {
            t += Duration::from_millis(33);
            p.colors_at(t);
        }
        assert_eq!(p.colors_at(again), direct, "every pass is the same");
        assert!(lit(&direct) > 0);
        // A later pass does not start with the dark before the first press.
        let mut p = Player::new(&layout, &layers);
        for ms in [3_000, 5_100, 7_200] {
            assert!(lit(&p.colors_at(Duration::from_millis(ms))) > 0, "{ms} ms");
        }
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
}
