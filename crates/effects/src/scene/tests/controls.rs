//! What the editor offers does something: every colour of a scene can be seen, every direction looks its own.

use led_core::{Direction, EffectSpec, KeyState, Layer, Rgb, Scene};

use super::{DIRECTIONS, FRAME, Run, in_parallel, stack};
use crate::testing::board_60;

/// `s` as the one layer, at speed 1.
fn of(s: Scene, colors: Vec<Rgb>, direction: Direction) -> [Layer; 1] {
    [Layer::new(EffectSpec::Scene {
        scene: s,
        colors,
        speed: 1.0,
        direction,
        settings: Default::default(),
    })]
}

/// Whether two stacks ever differ by `by` of 255 on a channel of some key: in 40 s with 3 presses a second, then a key
/// held for 2 s, a pause, a tap and a pause, for what shows only then.
pub(super) fn differ(a: &[Layer], b: &[Layer], by: u8) -> bool {
    let run = |layers| Run::new(stack(layers), board_60());
    let (mut a, mut b) = (run(a), run(b));
    (0..3240).any(|frame| {
        let press = frame / 20;
        let slot = (press * 23 + 5) % a.grid.len();
        let strokes: &[(usize, KeyState)] = match frame {
            2400 | 2880 => &[(5, KeyState::Down)],
            2520 | 2888 => &[(5, KeyState::Up)],
            2401.. => &[],
            _ if frame % 20 == 0 => &[(slot, KeyState::Down)],
            _ if frame % 20 == 8 => &[(slot, KeyState::Up)],
            _ => &[],
        };
        let (x, y) = (a.play(FRAME, strokes).0, b.play(FRAME, strokes).0);
        x.iter().zip(&y).any(|(x, y)| {
            let [x, y] = [x.rgb, y.rgb];
            x.r.abs_diff(y.r)
                .max(x.g.abs_diff(y.g))
                .max(x.b.abs_diff(y.b))
                >= by
        })
    })
}

#[test]
fn every_default_colour_can_be_seen() {
    let failed = in_parallel(Scene::ALL, |&s| {
        let colors = s.default_colors();
        let unseen = (0..colors.len()).filter(|&i| {
            let mut without = colors.clone();
            without[i] = Rgb::BLACK;
            // A black entry changes nothing.
            colors[i] != Rgb::BLACK
                && !differ(
                    &of(s, colors.clone(), Direction::Right),
                    &of(s, without, Direction::Right),
                    40,
                )
        });
        unseen
            .map(|i| format!("{s:?}: colour {} of {}", i + 1, colors.len()))
            .collect()
    });
    assert!(failed.is_empty(), "nobody can see: {failed:#?}");
}

/// These two spread the whole list over their light, so a longer list shows too.
#[test]
fn portal_and_water_drop_show_every_colour_of_a_list() {
    let list = [
        Rgb::new(255, 0, 0),
        Rgb::new(0, 255, 0),
        Rgb::new(0, 0, 255),
        Rgb::new(255, 255, 0),
    ];
    let cases = [
        (Scene::Portal, 4),
        (Scene::WaterDrop, 3),
        (Scene::WaterDrop, 4),
    ];
    for (s, n) in cases {
        for i in 0..n {
            let mut without = list[..n].to_vec();
            without[i] = Rgb::BLACK;
            let with = of(s, list[..n].to_vec(), Direction::Right);
            assert!(
                differ(&with, &of(s, without, Direction::Right), 40),
                "{s:?}: colour {} of {n}",
                i + 1
            );
        }
    }
}

#[test]
fn every_offered_direction_looks_different() {
    let failed = in_parallel(Scene::ALL, |&s| {
        let mut failed = Vec::new();
        if !s.uses_direction() {
            return failed;
        }
        for (i, &one) in DIRECTIONS.iter().enumerate() {
            for &other in &DIRECTIONS[i + 1..] {
                if !differ(
                    &of(s, s.default_colors(), one),
                    &of(s, s.default_colors(), other),
                    40,
                ) {
                    failed.push(format!("{s:?}: {one:?} and {other:?}"));
                }
            }
        }
        failed
    });
    assert!(failed.is_empty(), "the same: {failed:#?}");
}
