//! A pressed key always answers, and keeps answering while it is held.

use led_core::{Direction, KeyId, KeyState, Rgb, Scene};

use super::{FRAME, Run, in_parallel, on_keyboard, reactive, scene_with};
use crate::{
    Next, Rgba,
    testing::{board_60, light},
};

fn on_board(s: Scene, colors: Vec<Rgb>) -> Run {
    let mut run = Run::new(on_keyboard(s, colors, 1.0, Direction::Right), board_60());
    run.idle(FRAME);
    run
}

/// The brightest channel, `0.0..=1.0`, of a pixel of the keyboard.
fn value(px: Rgba) -> f32 {
    f32::from(px.rgb.r.max(px.rgb.g).max(px.rgb.b)) / 255.0
}

#[test]
fn a_pressed_key_answers_in_the_same_frame() {
    let mut failed = Vec::new();
    for s in reactive() {
        for slot in 0..board_60().keys.len() {
            let mut run = Run::new(scene_with(s, vec![Rgb::WHITE], 1.0), board_60());
            run.idle(FRAME);
            let (out, _) = run.frame(FRAME, &[slot], KeyState::Down);
            let key = run.layout.keys[slot].id.base();
            let level = out
                .iter()
                .zip(&run.layout.keys)
                .filter(|(_, k)| k.id.base() == key)
                .map(|(px, _)| light(*px))
                .fold(0.0, f32::max);
            if level <= 0.4 {
                failed.push(format!("{s:?}: key {slot} is at {level}"));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// A segmented space bar is one key: a press answers on all of it in the first frame.
#[test]
fn a_space_press_answers_on_the_whole_bar() {
    let bar: Vec<usize> = board_60()
        .keys
        .iter()
        .enumerate()
        .filter(|(_, k)| k.id.base() == KeyId::Space)
        .map(|(slot, _)| slot)
        .collect();
    assert_eq!(bar.len(), 5);
    let mut failed = Vec::new();
    for s in reactive() {
        let mut run = Run::new(scene_with(s, vec![Rgb::WHITE], 1.0), board_60());
        run.idle(FRAME);
        let (out, _) = run.frame(FRAME, &[bar[2]], KeyState::Down);
        let levels: Vec<f32> = bar.iter().map(|&i| light(out[i])).collect();
        if !levels.iter().all(|&l| l > 0.4) {
            failed.push(format!("{s:?}: {levels:.2?}"));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// A palm on the board: every key down in one frame lights within 100 ms.
#[test]
fn keys_pressed_all_at_once_all_answer() {
    let failed = in_parallel(&reactive(), |&s| {
        let mut failed = Vec::new();
        for colors in [vec![Rgb::WHITE], s.default_colors()] {
            let mut run = on_board(s, colors);
            let keys: Vec<usize> = (0..run.grid.len()).collect();
            let mut best = vec![0.0f32; keys.len()];
            for frame in 0..6 {
                let down: &[usize] = if frame == 0 { &keys } else { &[] };
                let (out, _) = run.frame(FRAME, down, KeyState::Down);
                for (best, px) in best.iter_mut().zip(out) {
                    *best = best.max(value(px));
                }
            }
            let dark = best.iter().filter(|&&v| v < 0.4).count();
            if dark > 0 {
                failed.push(format!("{s:?}: {dark} keys do not answer"));
            }
        }
        failed
    });
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Backspace, an arrow key: ten presses at 8 a second, each one shows.
#[test]
fn one_key_pressed_again_and_again_answers_every_time() {
    let failed = in_parallel(&reactive(), |&s| {
        let mut run = on_board(s, vec![Rgb::WHITE]);
        let mut missed = 0;
        for _ in 0..10 {
            let mut best = 0.0f32;
            for frame in 0..8 {
                let strokes: &[(usize, KeyState)] = match frame {
                    0 => &[(30, KeyState::Down)],
                    4 => &[(30, KeyState::Up)],
                    _ => &[],
                };
                let (out, _) = run.play(FRAME, strokes);
                if frame < 6 {
                    best = best.max(value(out[30]));
                }
            }
            missed += usize::from(best < 0.4);
        }
        if missed > 0 {
            vec![format!("{s:?}: {missed} of 10 presses do not answer")]
        } else {
            Vec::new()
        }
    });
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The light under the finger that holds a key stays, however much is typed elsewhere.
#[test]
fn a_held_key_keeps_its_light_while_others_are_typed() {
    const HELD: usize = 30;
    let elsewhere = [0, 1, 2, 55, 56, 57, 12, 13];
    let failed = in_parallel(&reactive(), |&s| {
        // The most the held key shows after the taps are over, with them and without.
        let best = |taps: usize| {
            let mut run = on_board(s, vec![Rgb::WHITE]);
            run.frame(FRAME, &[HELD], KeyState::Down);
            let mut best = 0.0f32;
            for frame in 0..300 {
                let tap = frame / 8;
                let state = match frame % 8 {
                    0 => Some(KeyState::Down),
                    4 => Some(KeyState::Up),
                    _ => None,
                };
                let strokes: Vec<_> = state
                    .filter(|_| tap < taps)
                    .map(|state| (elsewhere[tap % elsewhere.len()], state))
                    .into_iter()
                    .collect();
                let (out, _) = run.play(FRAME, &strokes);
                if frame >= 200 {
                    best = best.max(value(out[HELD]));
                }
            }
            best
        };
        let (alone, busy) = (best(0), best(20));
        if busy < alone - 0.2 {
            vec![format!("{s:?}: {alone:.2} alone, {busy:.2} after 20 taps")]
        } else {
            Vec::new()
        }
    });
    assert!(failed.is_empty(), "{failed:#?}");
}

/// A scene made new while a key is down (a hotkey switched the profile) does nothing when it comes up.
#[test]
fn a_release_without_a_press_does_nothing() {
    for s in reactive() {
        let mut run = on_board(s, s.default_colors());
        let keys: Vec<usize> = (0..run.grid.len()).collect();
        let (out, next) = run.frame(FRAME, &keys, KeyState::Up);
        assert!(out.iter().all(|px| px.rgb == Rgb::BLACK), "{s:?} lights up");
        assert_eq!(next, Next::OnInput, "{s:?}");
    }
}
