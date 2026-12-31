//! What the rules say of a made-up board fed with frames. The colours are dim enough that the older measure of the
//! brightest channel stays out of it, unless a test says otherwise.

use led_core::{KeyDef, KeyId, Layout, LayoutVariant, Rgb};

use super::{Found, SECOND, Watch};
use crate::flash::{Rule, area::Sight};

const OFF: Rgb = Rgb::BLACK;
/// A general flash against black, 0.13 of luminance; its brightest channel moves 0.39, under the older measure.
const GREY: Rgb = Rgb::new(100, 100, 100);
/// A red flash against black and no general one: 0.03 of luminance.
const RED: Rgb = Rgb::new(100, 0, 0);

/// What `lit` makes of a board in three seconds: the colour of each key in each frame. The first rule broken.
fn play(layout: &Layout, lit: impl Fn(u32, &KeyDef) -> Rgb) -> Option<Found> {
    play_at(1.0, layout, lit)
}

/// [`play`] of a look at brightness `light`.
fn play_at(light: f32, layout: &Layout, lit: impl Fn(u32, &KeyDef) -> Rgb) -> Option<Found> {
    let sight = Sight::new(layout);
    let mut watch = Watch::new(&sight, layout.keys.len(), light);
    (0..3 * SECOND).find_map(|frame| {
        let colors: Vec<Rgb> = layout.keys.iter().map(|k| lit(frame, k)).collect();
        watch.frame(frame, &colors)
    })
}

/// Lit for the first half of each of `times` periods a second.
fn on(frame: u32, times: u32) -> bool {
    (frame * times * 2 / SECOND).is_multiple_of(2)
}

/// `color` in the keys `of` picks, `times` a second.
fn blink(layout: &Layout, color: Rgb, times: u32, of: impl Fn(&KeyDef) -> bool) -> Option<Found> {
    play(layout, |frame, key| {
        if of(key) && !on(frame, times) {
            color
        } else {
            OFF
        }
    })
}

fn rule(found: Option<Found>) -> Option<Rule> {
    found.map(|f| f.rule)
}

/// Whether the key lies in the block of `w` by `h` keys with its corner at `[x, y]`.
fn block(key: &KeyDef, [x, y, w, h]: [f32; 4]) -> bool {
    let [kx, ky, ..] = key.rect;
    kx >= x && kx < x + w && ky >= y && ky < y + h
}

#[test]
fn one_key_passes_and_the_area_is_what_counts() {
    let board = Layout::generic_grid(5, 15);
    assert_eq!(
        rule(blink(&board, GREY, 5, |k| block(k, [3., 2., 1., 1.]))),
        None
    );
    // Three keys are under the area, four are over it.
    assert_eq!(
        rule(blink(&board, GREY, 5, |k| block(k, [3., 2., 3., 1.]))),
        None
    );
    let four = blink(&board, GREY, 5, |k| block(k, [3., 2., 2., 2.])).unwrap();
    assert_eq!((four.rule, four.per_second), (Rule::General, 4));
    assert!((four.units - 4.0).abs() < 0.05, "{four:?}");
}

/// The same six keys: in two places a circle of sight cannot hold both of, and side by side.
#[test]
fn keys_far_apart_do_not_add_up() {
    let board = Layout::generic_grid(5, 15);
    let apart = |k: &KeyDef| block(k, [0., 0., 3., 1.]) || block(k, [12., 4., 3., 1.]);
    assert_eq!(rule(blink(&board, GREY, 5, apart)), None);
    let together = |k: &KeyDef| block(k, [0., 0., 3., 1.]) || block(k, [0., 1., 3., 1.]);
    assert_eq!(rule(blink(&board, GREY, 5, together)), Some(Rule::General));
}

#[test]
fn three_flashes_a_second_pass_and_four_do_not() {
    let board = Layout::generic_grid(3, 3);
    assert_eq!(rule(blink(&board, GREY, 3, |_| true)), None);
    assert_eq!(rule(blink(&board, GREY, 4, |_| true)), Some(Rule::General));
}

/// Every other key, out of step: as bright overall in every frame, but each key flashes, and a key is far larger than
/// the fine checkerboard WCAG leaves out.
#[test]
fn a_checkerboard_out_of_step_flashes() {
    let board = Layout::generic_grid(4, 4);
    let found = play(&board, |frame, key| {
        let odd = (key.rect[0] + key.rect[1]) as u32 % 2 == 1;
        if on(frame, 5) == odd { GREY } else { OFF }
    });
    assert_eq!(rule(found), Some(Rule::General));
}

#[test]
fn a_red_flash_counts_on_its_own() {
    let board = Layout::generic_grid(5, 15);
    let found = blink(&board, RED, 5, |k| block(k, [3., 2., 2., 2.]));
    assert_eq!(rule(found), Some(Rule::Red));
    assert_eq!(
        rule(blink(&board, RED, 5, |k| block(k, [3., 2., 3., 1.]))),
        None
    );
}

/// A space bar is one key and more than the area; a key of 2 units is not.
#[test]
fn a_large_key_counts_by_its_size() {
    let bar = |width: f32| Layout {
        id: "bar".into(),
        name: "Bar".into(),
        model: "Bar".into(),
        variant: LayoutVariant::Ansi,
        verified: false,
        keys: vec![KeyDef {
            id: KeyId::Space,
            label: "Space".into(),
            rect: [0.0, 0.0, width, 1.0],
            matrix: (0, 0),
        }],
        size: [width, 1.0],
    };
    assert_eq!(rule(blink(&bar(2.0), GREY, 5, |_| true)), None);
    assert_eq!(
        rule(blink(&bar(6.25), GREY, 5, |_| true)),
        Some(Rule::General)
    );
}

/// No key flashes more than 3 times a second, but two blocks side by side take turns: the eye gets 6.
#[test]
fn areas_that_take_turns_are_counted_together() {
    let board = Layout::generic_grid(3, 6);
    let turns = |first: [f32; 4], second: [f32; 4]| {
        play(&board, |frame, key| {
            // Six slots of 10 frames a second, lit for the first 5 of each, the blocks in turn.
            let lit = frame % 10 >= 5;
            let mine = if (frame / 10).is_multiple_of(2) {
                first
            } else {
                second
            };
            if lit && block(key, mine) { GREY } else { OFF }
        })
    };
    let found = turns([0., 0., 2., 3.], [2., 0., 2., 3.]).unwrap();
    assert_eq!((found.rule, found.per_second), (Rule::GeneralInTurns, 4));
    // Small ones may: what takes turns is under the area.
    assert_eq!(rule(turns([0., 0., 3., 1.], [3., 0., 3., 1.])), None);
    // With no dark between them the light only moves from one to the other.
    let found = play(&board, |frame, key| {
        let mine = if (frame / 10).is_multiple_of(2) {
            0.
        } else {
            2.
        };
        if block(key, [mine, 0., 2., 3.]) {
            GREY
        } else {
            OFF
        }
    });
    assert_eq!(rule(found), None);
}

/// A column of light that runs along the board six keys a second lights each key once: nothing flashes.
#[test]
fn light_that_moves_is_no_flash() {
    let board = Layout::generic_grid(5, 15);
    let found = play(&board, |frame, key| {
        if key.rect[0] as u32 == (frame / 10) % 15 {
            GREY
        } else {
            OFF
        }
    });
    assert_eq!(rule(found), None);
}

/// Two bars take turns as in the test above, but as each lights a small white key in it goes dark: more keys get
/// brighter than darker, yet the light there hardly grows.
#[test]
fn keys_that_brighten_while_the_light_hardly_grows_are_no_flash() {
    let key = |id, rect| KeyDef {
        id,
        label: String::new(),
        rect,
        matrix: (0, 0),
    };
    let board = Layout {
        id: "bars".into(),
        name: "Bars".into(),
        model: "Bars".into(),
        variant: LayoutVariant::Ansi,
        verified: false,
        keys: vec![
            key(KeyId::KeyA, [0.0, 0.0, 4.25, 1.0]),
            key(KeyId::KeyS, [1.875, 1.0, 0.5, 0.5]),
            key(KeyId::KeyD, [0.0, 1.5, 4.25, 1.0]),
            key(KeyId::KeyF, [1.875, 2.5, 0.5, 0.5]),
        ],
        size: [4.25, 3.0],
    };
    let turns = |small: Rgb| {
        play(&board, |frame, k| {
            let lit = frame % 10 >= 5;
            let second = (frame / 10) % 2 == 1;
            let mine = second == matches!(k.id, KeyId::KeyD | KeyId::KeyF);
            match k.id {
                KeyId::KeyA | KeyId::KeyD if lit && mine => GREY,
                KeyId::KeyS | KeyId::KeyF if !(lit && mine) => small,
                _ => OFF,
            }
        })
    };
    assert_eq!(rule(turns(OFF)), Some(Rule::GeneralInTurns));
    assert_eq!(rule(turns(Rgb::WHITE)), None);
}

/// `color` as a board at `light` of its brightness gets it.
fn dimmed(color: Rgb, light: f32) -> Rgb {
    let at = |c: u8| (f32::from(c) * light).round() as u8;
    Rgb::new(at(color.r), at(color.g), at(color.b))
}

/// Two bars take turns, and as each lights a key half its size steps down a little. At full light that step counts
/// and holds what brightened under the area; on a dimmed board it is too small to count, and the bars alone are over.
#[test]
fn what_would_flash_on_a_dimmed_board_is_found_at_full_light() {
    let key = |id, rect| KeyDef {
        id,
        label: String::new(),
        rect,
        matrix: (0, 0),
    };
    let board = Layout {
        id: "bars".into(),
        name: "Bars".into(),
        model: "Bars".into(),
        variant: LayoutVariant::Ansi,
        verified: false,
        keys: vec![
            key(KeyId::KeyA, [0.0, 0.0, 4.25, 1.0]),
            key(KeyId::KeyS, [1.125, 1.0, 2.0, 0.5]),
            key(KeyId::KeyD, [0.0, 1.5, 4.25, 1.0]),
            key(KeyId::KeyF, [1.125, 2.5, 2.0, 0.5]),
        ],
        size: [4.25, 3.0],
    };
    for light in [1.0, 0.9, 0.7] {
        let found = play(&board, |frame, k| {
            let second = (frame / 10) % 2 == 1;
            let mine = second == matches!(k.id, KeyId::KeyD | KeyId::KeyF);
            let lit = frame % 10 >= 5 && mine;
            let color = match k.id {
                KeyId::KeyA | KeyId::KeyD if lit => Rgb::new(150, 150, 150),
                KeyId::KeyS | KeyId::KeyF if lit => Rgb::new(170, 170, 170),
                KeyId::KeyS | KeyId::KeyF => Rgb::new(195, 195, 195),
                _ => OFF,
            };
            dimmed(color, light)
        });
        assert_eq!(rule(found), Some(Rule::GeneralInTurns), "at {light}");
    }
}

/// As the test above, with steps of the small keys that still count at 40 % and no longer at 37 %: found only when
/// the look's own brightness is one of the boards.
#[test]
fn the_looks_own_brightness_is_one_of_the_boards() {
    let key = |id, rect| KeyDef {
        id,
        label: String::new(),
        rect,
        matrix: (0, 0),
    };
    let board = Layout {
        id: "bars".into(),
        name: "Bars".into(),
        model: "Bars".into(),
        variant: LayoutVariant::Ansi,
        verified: false,
        keys: vec![
            key(KeyId::KeyA, [0.0, 0.0, 4.25, 1.0]),
            key(KeyId::KeyS, [1.125, 1.0, 2.0, 0.5]),
            key(KeyId::KeyD, [0.0, 1.5, 4.25, 1.0]),
            key(KeyId::KeyF, [1.125, 2.5, 2.0, 0.5]),
        ],
        size: [4.25, 3.0],
    };
    let turns = |frame: u32, k: &KeyDef| {
        let second = (frame / 10) % 2 == 1;
        let mine = second == matches!(k.id, KeyId::KeyD | KeyId::KeyF);
        let lit = frame % 10 >= 5 && mine;
        match k.id {
            KeyId::KeyA | KeyId::KeyD if lit => Rgb::WHITE,
            KeyId::KeyS | KeyId::KeyF if lit => Rgb::new(110, 110, 110),
            KeyId::KeyS | KeyId::KeyF => Rgb::WHITE,
            _ => OFF,
        }
    };
    assert_eq!(rule(play(&board, turns)), None);
    assert_eq!(
        rule(play_at(0.37, &board, turns)),
        Some(Rule::GeneralInTurns)
    );
}

/// The older measure of the scenes stays beside WCAG's: one key, by its brightest channel.
#[test]
fn one_key_from_dark_to_full_is_still_refused_by_the_older_measure() {
    let board = Layout::generic_grid(3, 3);
    let found = blink(&board, Rgb::WHITE, 5, |k| block(k, [1., 1., 1., 1.]));
    assert_eq!(rule(found), Some(Rule::Brightness));
}
