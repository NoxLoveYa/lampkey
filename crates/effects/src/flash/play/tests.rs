//! What [`check`] finds in whole stacks.

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use led_core::{BlendMode, EffectKind, EffectSpec, KeyId, Layer, Layout, Rgb};

use super::{Flash, Scope, Verdict, check, judge};
use crate::{flash::Hands, testing::board_60};

const SHORT: Scope = Scope {
    idle: 10,
    typing: 20,
    alone: &[],
    later: (&[], 0),
    light: 1.0,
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

/// Keys of one unit and no split space bar: a press there is one press, and sends one ring.
fn plain() -> Layout {
    Layout::generic_grid(5, 14)
}

/// Rings from ten presses a second cross the same keys more often than three times in one; one ring does not.
fn ripple() -> Layer {
    Layer::new(EffectSpec::Ripple {
        colors: vec![Rgb::WHITE],
        speed: 4.0,
        settings: Default::default(),
    })
}

/// Black with nobody typing: a strobe that shows only on a key while it is pressed, and while it fades after.
fn revealed(fade_speed: f32) -> Vec<Layer> {
    let press = Layer {
        blend: BlendMode::Reveal,
        ..Layer::new(EffectSpec::Fade {
            colors: vec![Rgb::WHITE],
            speed: fade_speed,
            settings: Default::default(),
        })
    };
    vec![press, strobe()]
}

fn refused(verdict: Verdict) -> Flash {
    match verdict {
        Verdict::Flashes(flash) => flash,
        other => panic!("{other:?}"),
    }
}

fn warned(verdict: Verdict) -> Flash {
    match verdict {
        Verdict::WhileTyping(flash) => flash,
        other => panic!("{other:?}"),
    }
}

fn flashing(verdict: Verdict) -> String {
    refused(verdict).to_string()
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
fn a_flash_of_fast_typing_alone_warns_and_does_not_refuse() {
    let stage = [on(plain(), vec![ripple(), still()])];
    let found = warned(check(&stage, SHORT, LONG));
    assert_eq!(found.hands, Hands::Fast, "{found}");
    assert!(found.per_second > 3 && found.keys() > 3, "{found}");
    let untouched = Scope { typing: 0, ..SHORT };
    assert_eq!(check(&stage, untouched, LONG), Verdict::Passes);
}

#[test]
fn a_calm_board_that_flashes_under_one_key_is_refused() {
    // The fade is over before the strobe has flashed four times: only a held key shows it.
    let held = refused(check(&[on(board_60(), revealed(4.0))], SHORT, LONG));
    assert_eq!(held.hands, Hands::OneKey, "{held}");
    assert_eq!(held.doing, "one key held", "{held}");
    // A fade of 11 s: one tap, and it goes on by itself.
    let tapped = refused(check(&[on(board_60(), revealed(0.1))], SHORT, LONG));
    assert_eq!(tapped.doing, "one key pressed once", "{tapped}");
}

/// A stage that only warns, before one that flashes with nobody typing.
#[test]
fn a_warning_never_stands_in_for_a_refusal() {
    let stages = [
        on(plain(), vec![ripple(), still()]),
        on(Layout::generic_grid(2, 3), vec![strobe()]),
    ];
    let found = refused(check(&stages, SHORT, LONG));
    assert_eq!(
        (found.layout.as_str(), found.hands),
        ("generic-2x3", Hands::Off)
    );
}

#[test]
fn the_worst_of_typing_is_told_whichever_layout_comes_first() {
    let layers = vec![ripple(), still()];
    let big = on(plain(), layers.clone());
    let small = on(Layout::generic_grid(3, 6), layers);
    warned(check(std::slice::from_ref(&small), SHORT, LONG));
    let worst = warned(check(std::slice::from_ref(&big), SHORT, LONG));
    for stages in [[small.clone(), big.clone()], [big, small]] {
        assert_eq!(warned(check(&stages, SHORT, LONG)), worst);
    }
}

/// With no typing, the keys asked for are pressed and held all the same, and no others are.
#[test]
fn a_few_keys_are_pressed_with_no_typing() {
    let grid = plain();
    let mut layers = revealed(4.0);
    for layer in &mut layers {
        layer.mask = Some([KeyId::Grid(7)].into());
    }
    let stage = [on(grid, layers)];
    let none = Scope { typing: 0, ..SHORT };
    assert_eq!(check(&stage, none, LONG), Verdict::Passes);
    let other = Scope {
        alone: &[KeyId::Grid(8), KeyId::KeyQ],
        ..none
    };
    assert_eq!(check(&stage, other, LONG), Verdict::Passes);
    let it = Scope {
        alone: &[KeyId::Grid(7)],
        ..none
    };
    let held = refused(check(&stage, it, LONG));
    assert_eq!(held.doing, "one key held", "{held}");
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
        ..SHORT
    };
    let said = flashing(check(&stage, later, LONG));
    assert!(said.contains("8640"), "{said}");
}

/// A stack that answers keys is played with nobody typing at the later times too.
#[test]
fn a_reaction_to_typing_is_also_played_idle_later_on_the_clock() {
    let stage = [on(board_60(), vec![ripple(), strobe()])];
    let later = Scope {
        idle: 0,
        typing: 0,
        later: (&[86_400], 5),
        ..SHORT
    };
    let found = refused(check(&stage, later, LONG));
    assert_eq!(found.hands, Hands::Off, "{found}");
}

#[test]
fn a_check_that_cannot_finish_says_so_and_never_passes() {
    let stage = [on(board_60(), vec![still(), strobe()])];
    assert_eq!(check(&stage, SHORT, Duration::ZERO), Verdict::TooLong);
}

/// The time runs out in the last second of typing, long after the flash was found: a warning would let through a
/// preset that was not checked to the end.
#[test]
fn running_out_of_time_while_typing_refuses() {
    let stage = [on(plain(), vec![ripple(), still()])];
    let looks = AtomicUsize::new(0);
    let look = || looks.fetch_add(1, Ordering::Relaxed) + 1;
    warned(judge(&stage, SHORT, &|| look() == 0));
    let last = looks.swap(0, Ordering::Relaxed);
    assert_eq!(judge(&stage, SHORT, &|| look() >= last), Verdict::TooLong);
}
