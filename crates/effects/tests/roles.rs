//! The role an effect has in a look is what it does on a keyboard: a base lights most keys at any moment, an animated
//! one leaves them to the layer below.

use std::time::Duration;

use effects::{Compositor, KeyGrid};
use led_core::{EffectKind, EffectSpec, Layer, Layout, Role, Scene};

/// A key this bright is lit to the eye, also next to a full one.
const LIT: u8 = 24;

/// The share of lit keys that parts the two: a base lights at least this much, an animated effect less.
const MOST: f32 = 0.43;

/// The share of the keys of a 60 % board that `kind` lights, on average over a minute.
fn share_lit(kind: EffectKind) -> f32 {
    let layout = Layout::from_json(include_str!(
        "../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
    ))
    .unwrap();
    let grid = KeyGrid::from_layout(&layout);
    let mut comp = Compositor::new(&[Layer::new(EffectSpec::default_for(kind))]);
    let step = Duration::from_millis(50);
    let (mut lit, mut all) = (0, 0);
    for i in 0..1200 {
        let (frame, _) = comp.render(&grid.ctx(step * i, step, &[]));
        // The first seconds are how a scene begins, not what it is.
        if i >= 100 && i % 10 == 0 {
            all += frame.iter().count();
            lit += frame
                .iter()
                .filter(|c| c.r.max(c.g).max(c.b) >= LIT)
                .count();
        }
    }
    lit as f32 / all as f32
}

#[test]
fn a_base_lights_most_of_the_board_and_an_animated_effect_leaves_it_to_the_layer_below() {
    let scenes = Scene::ALL.iter().map(|&s| EffectKind::Scene(s));
    for kind in EffectKind::ALL.into_iter().chain(scenes) {
        let lit = share_lit(kind);
        let right = match kind.role() {
            Role::Base => lit >= MOST,
            Role::Animated => (0.1..MOST).contains(&lit),
            Role::Reactive | Role::Painted => lit == 0.0,
        };
        assert!(right, "{kind:?} is {:?} and lights {lit:.2}", kind.role());
    }
}
