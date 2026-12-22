//! A long list: what was scrolled away is forgotten.

use gui::{CoverGroup, PresetsUi, Screen};
use slint::{ComponentHandle, LogicalPosition, Model as _, platform::WindowEvent};

use super::samples::{LONG, go_to, on_board};
use crate::support::{daemon::Ctx, settle};

fn many(count: usize) -> Ctx {
    let long = "A very long preset name that nobody would ever type twice, maybe";
    let files: Vec<(String, String)> = (0..count)
        .map(|i| (format!("p{i}.json"), LONG.1.replace(long, &format!("P {i:03}"))))
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&**a, &**b)).collect();
    let c = on_board("60he-plus-ansi", &files);
    go_to(&c, Screen::Presets);
    c.window.global::<PresetsUi>().invoke_source_picked(1);
    c.pump();
    settle();
    assert_eq!(c.window.global::<PresetsUi>().get_cards().row_count(), count);
    c
}

fn wheel(c: &Ctx, y: f32) {
    c.window.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(500.0, 500.0),
        delta_x: 0.0,
        delta_y: y,
    });
    settle();
}

fn held(c: &Ctx) -> (usize, usize) {
    c.app.covers_held(CoverGroup::Presets)
}

/// Three columns and five rows at most exist at once at 1100 x 700, and the card Tab goes to.
fn assert_few(c: &Ctx, when: &str) {
    let (in_view, pictures) = held(c);
    assert!(in_view <= 12, "{when}: {in_view} covers count as in view");
    assert!(pictures <= 19, "{when}: {pictures} pictures are kept");
    assert!(pictures >= in_view, "{when}: a cover in view has no picture");
}

/// A jump, as of the scroll bar, destroys rows without a word from their cards.
#[test]
fn covers_scrolled_far_away_are_forgotten() {
    let c = many(160);
    assert_few(&c, "at the top");
    for _ in 0..6 {
        wheel(&c, -3000.0);
        assert_few(&c, "on the way down");
    }
    for _ in 0..6 {
        wheel(&c, 3000.0);
    }
    assert_few(&c, "back at the top");
    for _ in 0..90 {
        wheel(&c, -200.0);
    }
    assert_few(&c, "scrolled through");
}
