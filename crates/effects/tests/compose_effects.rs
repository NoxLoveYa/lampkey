//! The built-in effects through the public API: `Compositor` over real layers.

use std::{collections::BTreeMap, time::Duration};

use effects::{Compositor, KeyGrid, Next};
use led_core::{EffectKind, EffectSpec, KeyEvent, KeyId, KeyState, Layer, Layout, Rgb};

const RED: Rgb = Rgb::new(255, 0, 0);
const WHITE: Rgb = Rgb::WHITE;

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn grid(rows: u8, cols: u8) -> KeyGrid {
    KeyGrid::from_layout(&Layout::generic_grid(rows, cols))
}

fn wave() -> EffectSpec {
    EffectSpec::default_for(EffectKind::Wave)
}

fn press(cell: u16, state: KeyState, t: Duration) -> KeyEvent {
    KeyEvent {
        key: KeyId::Grid(cell),
        state,
        t,
    }
}

#[test]
fn paint_over_wave_shows_paint_on_its_keys_and_the_wave_elsewhere() {
    let g = grid(1, 4);
    let paint = EffectSpec::Paint {
        keys: BTreeMap::from([(KeyId::Grid(1), RED), (KeyId::Grid(3), WHITE)]),
    };
    let t = ms(1234);
    let ctx = g.ctx(t, ms(16), &[]);
    let (waves, _) = Compositor::new(&[Layer::new(wave())]).render(&ctx);
    let (both, next) = Compositor::new(&[Layer::new(paint), Layer::new(wave())]).render(&ctx);
    assert_eq!(both[1], RED);
    assert_eq!(both[3], WHITE);
    assert_eq!(both[0], waves[0]);
    assert_eq!(both[2], waves[2]);
    assert_ne!(waves[0], Rgb::BLACK);
    // The wave keeps animating, so the stack does too.
    assert!(matches!(next, Next::At(at) if at > t));
}

#[test]
fn paint_alone_is_static_and_lets_black_show() {
    let g = grid(1, 3);
    let spec = EffectSpec::Paint {
        keys: BTreeMap::from([(KeyId::Grid(0), RED)]),
    };
    let (frame, next) = Compositor::new(&[Layer::new(spec)]).render(&g.ctx(ms(0), ms(0), &[]));
    assert_eq!(
        (frame[0], frame[1], frame[2]),
        (RED, Rgb::BLACK, Rgb::BLACK)
    );
    assert_eq!(next, Next::Static);
}

#[test]
fn reactive_layer_idles_at_on_input_and_wakes_on_a_press() {
    let g = grid(1, 5);
    for kind in [EffectKind::Ripple, EffectKind::Fade] {
        let mut c = Compositor::new(&[Layer::new(EffectSpec::default_for(kind))]);
        assert!(c.needs_input());
        let (frame, next) = c.render(&g.ctx(ms(0), ms(0), &[]));
        assert!(frame.iter().all(|px| *px == Rgb::BLACK), "{kind:?}");
        assert_eq!(next, Next::OnInput, "{kind:?}");

        let down = [press(2, KeyState::Down, ms(10))];
        let (frame, _) = c.render(&g.ctx(ms(10), ms(10), &down));
        assert_ne!(frame[2], Rgb::BLACK, "{kind:?}");

        let up = [press(2, KeyState::Up, ms(100))];
        let (_, next) = c.render(&g.ctx(ms(100), ms(90), &up));
        assert!(matches!(next, Next::At(_)), "{kind:?}");
        let (frame, next) = c.render(&g.ctx(ms(5000), ms(4900), &[]));
        assert!(frame.iter().all(|px| *px == Rgb::BLACK), "{kind:?}");
        assert_eq!(next, Next::OnInput, "{kind:?}");
    }
}

#[test]
fn a_reactive_layer_under_a_wave_still_sleeps_never_beyond_the_wave() {
    // The wave animates, so the merge is `At` even while the reactive layer is idle.
    let g = grid(1, 3);
    let layers = [
        Layer::new(EffectSpec::default_for(EffectKind::Ripple)),
        Layer::new(wave()),
    ];
    let (_, next) = Compositor::new(&layers).render(&g.ctx(ms(0), ms(0), &[]));
    assert!(matches!(next, Next::At(_)));
}

#[test]
fn every_effect_has_the_same_visual_speed_on_two_board_sizes() {
    // x = 0.5 is the middle key of a 3-wide board and the 5th of a 9-wide one.
    let (small, large) = (grid(1, 3), grid(1, 9));
    for kind in [
        EffectKind::Breathing,
        EffectKind::Wave,
        EffectKind::Spectrum,
    ] {
        let layers = [Layer::new(EffectSpec::default_for(kind))];
        for t in [ms(0), ms(1500), ms(7000)] {
            let (a, _) = Compositor::new(&layers).render(&small.ctx(t, ms(0), &[]));
            let (b, _) = Compositor::new(&layers).render(&large.ctx(t, ms(0), &[]));
            assert_eq!(a[1], b[4], "{kind:?} at {t:?}");
        }
    }
}

#[test]
fn every_colored_effect_renders_with_one_and_with_sixteen_colors() {
    let g = grid(2, 6);
    let down = [press(3, KeyState::Down, ms(10))];
    for kind in EffectKind::ALL
        .into_iter()
        .filter(|k| *k != EffectKind::Paint)
    {
        for n in [1usize, 2, 16] {
            let mut spec = EffectSpec::default_for(kind);
            *spec.colors_mut().unwrap() = (0..n as u8)
                .map(|i| Rgb::new(255 - i * 9, i * 16, 40))
                .collect();
            let layer = Layer::new(spec);
            layer.validate().unwrap();
            let mut c = Compositor::new(&[layer]);
            c.render(&g.ctx(ms(10), ms(10), &down));
            let (frame, _) = c.render(&g.ctx(ms(700), ms(690), &[]));
            assert_eq!(frame.len(), g.len(), "{kind:?} with {n} colors");
        }
    }
}
