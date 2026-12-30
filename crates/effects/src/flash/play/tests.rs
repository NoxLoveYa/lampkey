//! What [`check`] finds in whole stacks.

use std::time::Duration;

use led_core::{BlendMode, EffectKind, EffectSpec, Layer, Layout, Rgb};

use super::{Scope, Verdict, check};
use crate::testing::board_60;

const SHORT: Scope = Scope {
    idle: 10,
    typing: 20,
    later: (&[], 0),
};
const LONG: Duration = Duration::from_secs(120);

/// A colour cycle through black and white, 16 of them, at full speed: seven flashes a second, from a plain effect
/// with no setting of its own, which the limiter does not watch.
fn strobe() -> Layer {
    let colors = (0..16)
        .map(|i| if i % 2 == 0 { Rgb::BLACK } else { Rgb::WHITE })
        .collect();
    Layer::new(EffectSpec::Spectrum {
        speed: 4.0,
        colors,
        settings: Default::default(),
    })
}

fn still() -> Layer {
    Layer::new(EffectSpec::solid(Rgb::new(16, 32, 63)))
}

fn on(layout: Layout, layers: Vec<Layer>) -> (Layout, Vec<Layer>) {
    (layout, layers)
}

fn flashing(verdict: Verdict) -> String {
    match verdict {
        Verdict::Flashes(flash) => flash.to_string(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_strobe_is_found_on_any_layout_and_a_still_colour_passes() {
    for layout in [
        board_60(),
        Layout::generic_grid(1, 1),
        Layout::generic_grid(6, 21),
    ] {
        let said = flashing(check(&[on(layout.clone(), vec![strobe()])], SHORT, LONG));
        assert!(said.contains(&layout.id), "{said}");
        assert_eq!(
            check(&[on(layout, vec![still()])], SHORT, LONG),
            Verdict::Passes
        );
    }
}

/// The first layout that fails is named, whatever the threads do.
#[test]
fn every_layout_is_played_and_the_first_failure_is_told() {
    let only_on_the_second = [
        on(board_60(), vec![still()]),
        on(Layout::generic_grid(2, 3), vec![strobe()]),
        on(Layout::generic_grid(2, 4), vec![strobe()]),
    ];
    let said = flashing(check(&only_on_the_second, SHORT, LONG));
    assert!(said.contains("generic-2x3"), "{said}");
}

#[test]
fn a_reaction_to_typing_is_played_with_keys() {
    // Rings from ten presses a second cross the same keys more often than three times in one.
    let ripple = Layer::new(EffectSpec::Ripple {
        colors: vec![Rgb::WHITE],
        speed: 4.0,
        settings: Default::default(),
    });
    let stage = [on(board_60(), vec![ripple, still()])];
    let said = flashing(check(&stage, SHORT, LONG));
    assert!(said.contains("typing") || said.contains("key "), "{said}");
    let untouched = Scope { typing: 0, ..SHORT };
    assert_eq!(check(&stage, untouched, LONG), Verdict::Passes);
}

/// Each layer alone would pass: what reaches the keys is checked.
#[test]
fn the_layers_are_checked_as_they_mix() {
    let breathing = |colors: Vec<Rgb>, speed| {
        Layer::new(EffectSpec::Breathing {
            colors,
            speed,
            settings: Default::default(),
        })
    };
    let wave = Layer::new(EffectSpec::default_for(EffectKind::Wave));
    let contrast = Layer {
        blend: BlendMode::Contrast,
        ..breathing(vec![Rgb::WHITE], 4.0)
    };
    let both = [on(board_60(), vec![contrast, strobe(), wave])];
    flashing(check(&both, SHORT, LONG));
}

#[test]
fn a_flash_that_only_shows_later_on_the_clock_is_found() {
    let stage = [on(board_60(), vec![strobe()])];
    let later = Scope {
        idle: 0,
        typing: 0,
        later: (&[86_400], 5),
    };
    let said = flashing(check(&stage, later, LONG));
    assert!(said.contains("8640"), "{said}");
}

#[test]
fn a_check_that_cannot_finish_says_so_and_never_passes() {
    let stage = [on(board_60(), vec![still(), strobe()])];
    assert_eq!(check(&stage, SHORT, Duration::ZERO), Verdict::TooLong);
}
