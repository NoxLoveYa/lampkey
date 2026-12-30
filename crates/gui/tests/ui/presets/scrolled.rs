//! A long list: what was scrolled away is forgotten.

use gui::{CoverGroup, PresetsUi, Screen};
use slint::{ComponentHandle, Model as _};

use super::samples::{LONG, YOURS, go_to, on_board};
use crate::support::{daemon::Ctx, settle, wheel};

fn many(count: usize) -> Ctx {
    let long = "A very long preset name that nobody would ever type twice, maybe";
    let files: Vec<(String, String)> = (0..count)
        .map(|i| {
            (
                format!("p{i}.json"),
                LONG.1.replace(long, &format!("P {i:03}")),
            )
        })
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&**a, &**b)).collect();
    let c = on_board("60he-plus-ansi", &files);
    go_to(&c, Screen::Presets);
    c.window.global::<PresetsUi>().invoke_whose_picked(YOURS);
    c.pump();
    settle();
    let ui = c.window.global::<PresetsUi>();
    assert_eq!(ui.get_total(), count as i32);
    c
}

fn held(c: &Ctx) -> (usize, usize) {
    c.app.covers_held(CoverGroup::Presets)
}

/// At 1100 x 700 four rows of four are in view at most, and a row above and one below them exist, and the card Tab goes
/// to.
fn assert_few(c: &Ctx, when: &str) {
    let (in_view, pictures) = held(c);
    let cards = c.window.global::<PresetsUi>().get_cards().row_count();
    assert!(in_view <= 16, "{when}: {in_view} covers count as in view");
    assert!(pictures <= 21, "{when}: {pictures} pictures are kept");
    assert!(cards <= 25, "{when}: {cards} cards exist");
    assert!(
        pictures >= in_view,
        "{when}: a cover in view has no picture"
    );
}

/// A jump, as of the scroll bar, destroys rows without a word from their cards.
#[test]
fn covers_scrolled_far_away_are_forgotten() {
    let c = many(160);
    assert_few(&c, "at the top");
    for _ in 0..6 {
        wheel(&c.window, -3000.0);
        assert_few(&c, "on the way down");
    }
    for _ in 0..6 {
        wheel(&c.window, 3000.0);
    }
    assert_few(&c, "back at the top");
    for _ in 0..90 {
        wheel(&c.window, -200.0);
    }
    assert_few(&c, "scrolled through");
}
