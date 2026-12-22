//! Edits of an effect's color list in the inspector. The bounds are the spec's own (`MIN_COLORS` to
//! `MAX_COLORS`), so a list built here always validates.

use led_core::{
    Rgb,
    effect::{MAX_COLORS, MIN_COLORS},
};

use crate::{layer_view::Strip, picker::Hsv};

/// How far a new color sits around the hue circle from the one before it.
const HUE_STEP: f32 = 40.0;
/// A new color is at least this saturated and bright, so adding to a white or dark list still shows.
const NEW_MIN: f32 = 0.5;

/// The mix of two colors less than this apart in every channel looks like both of them.
const CLOSE: u8 = 96;

pub fn can_add(colors: &[Rgb]) -> bool {
    colors.len() < MAX_COLORS
}

pub fn can_remove(colors: &[Rgb]) -> bool {
    colors.len() > MIN_COLORS
}

/// Index of the color the editor shows: `selected`, or the last one when the list got shorter.
pub fn clamp_selected(selected: usize, len: usize) -> usize {
    selected.min(len.saturating_sub(1))
}

/// Appends a color (the last one, turned around the hue circle) and returns its index; `None` at the limit.
pub fn add(colors: &mut Vec<Rgb>) -> Option<usize> {
    if !can_add(colors) {
        return None;
    }
    colors.push(turned(colors.last().copied().unwrap_or(Rgb::WHITE)));
    Some(colors.len() - 1)
}

/// Puts a color after color `at` (the last one when there is no `at`) and returns its index; `None` at the limit. It is
/// the mix of its neighbours, the first follows the last, so a blend looks as before. Where they are close, a color
/// turned around the hue circle shows that there is a new one.
pub fn insert_after(colors: &mut Vec<Rgb>, at: usize) -> Option<usize> {
    if !can_add(colors) {
        return None;
    }
    let at = clamp_selected(at, colors.len());
    let (a, b) = (*colors.get(at)?, colors[(at + 1) % colors.len()]);
    let apart = |a: u8, b: u8| a.abs_diff(b);
    let far = apart(a.r, b.r).max(apart(a.g, b.g)).max(apart(a.b, b.b));
    let new = if far < CLOSE {
        turned(a)
    } else {
        Rgb::new(a.r.midpoint(b.r), a.g.midpoint(b.g), a.b.midpoint(b.b))
    };
    colors.insert(at + 1, new);
    Some(at + 1)
}

/// `color` turned around the hue circle, and visible.
fn turned(color: Rgb) -> Rgb {
    let hsv = Hsv::from_rgb(color, 0.0);
    Hsv {
        h: (hsv.h + HUE_STEP).rem_euclid(360.0),
        s: hsv.s.max(NEW_MIN),
        v: hsv.v.max(NEW_MIN),
    }
    .to_rgb()
}

/// Removes color `i` and returns the index to select next (the one that took its place, or the new last);
/// `None` when it is the only color or `i` is out of range.
pub fn remove(colors: &mut Vec<Rgb>, i: usize) -> Option<usize> {
    if !can_remove(colors) || i >= colors.len() {
        return None;
    }
    colors.remove(i);
    Some(clamp_selected(i, colors.len()))
}

/// Moves color `from` so it sits at index `to` (the others shift). False when nothing changed.
pub fn move_to(colors: &mut [Rgb], from: usize, to: usize) -> bool {
    if from >= colors.len() || to >= colors.len() || from == to {
        return false;
    }
    if from < to {
        colors[from..=to].rotate_left(1);
    } else {
        colors[to..=from].rotate_right(1);
    }
    true
}

/// Sets color `i`; false when there is none or it already has that color.
pub fn set(colors: &mut [Rgb], i: usize, color: Rgb) -> bool {
    match colors.get_mut(i) {
        Some(slot) if *slot != color => {
            *slot = color;
            true
        }
        _ => false,
    }
}

/// Where the selected swatch `selected` sits after swatch `from` moved to `to`.
pub fn follow(selected: usize, from: usize, to: usize) -> usize {
    if selected == from {
        to
    } else if from < selected && selected <= to {
        selected - 1
    } else if to <= selected && selected < from {
        selected + 1
    } else {
        selected
    }
}

/// The pieces of the gradient strip: each is a blend from its first to its second color. An open strip has one
/// piece between neighbours; a looped one adds the piece from the last color back to the first.
pub fn strip_pairs(colors: &[Rgb], shape: Strip) -> Vec<(Rgb, Rgb)> {
    let n = colors.len();
    let pieces = match shape {
        Strip::Open => n.saturating_sub(1),
        Strip::Loop => n,
    };
    (0..pieces)
        .map(|i| (colors[i], colors[(i + 1) % n]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(n: u8) -> Vec<Rgb> {
        (0..n).map(|i| Rgb::new(i, 0, 0)).collect()
    }

    #[test]
    fn add_stops_at_sixteen_and_the_new_color_differs() {
        let mut colors = vec![Rgb::new(255, 0, 0)];
        assert_eq!(add(&mut colors), Some(1));
        assert_ne!(colors[1], colors[0]);
        while colors.len() < MAX_COLORS {
            assert!(can_add(&colors));
            add(&mut colors).unwrap();
        }
        assert!(!can_add(&colors));
        assert_eq!(add(&mut colors), None);
        assert_eq!(colors.len(), 16);
    }

    #[test]
    fn a_color_comes_between_two() {
        let (a, b) = (Rgb::new(200, 0, 0), Rgb::new(0, 100, 0));
        let mut colors = vec![a, b];
        assert_eq!(insert_after(&mut colors, 0), Some(1));
        assert_eq!(colors, [a, Rgb::new(100, 50, 0), b]);
        // After the last one comes the first again.
        assert_eq!(insert_after(&mut colors, 9), Some(3));
        assert_eq!(colors[3], Rgb::new(100, 50, 0));
        // A mix of two that are alike would not show.
        let mut one = vec![a];
        assert_eq!(insert_after(&mut one, 0), Some(1));
        assert_ne!(one[1], a);
        let mut twins = vec![a, a, b];
        assert_eq!(insert_after(&mut twins, 0), Some(1));
        assert_ne!(twins[1], a);
        let mut full = vec![a; MAX_COLORS];
        assert_eq!(insert_after(&mut full, 3), None);
        assert_eq!(full.len(), MAX_COLORS);
        assert_eq!(insert_after(&mut Vec::new(), 0), None);
    }

    #[test]
    fn a_grey_or_dark_list_still_gets_a_visible_color() {
        for start in [Rgb::WHITE, Rgb::BLACK, Rgb::new(10, 10, 10)] {
            let mut colors = vec![start];
            add(&mut colors);
            let c = colors[1];
            assert!(
                c.r.max(c.g).max(c.b) >= 127 && c != start,
                "{start:?} -> {c:?}"
            );
        }
    }

    #[test]
    fn remove_keeps_one_and_picks_the_neighbour() {
        let mut colors = list(3);
        assert_eq!(remove(&mut colors, 1), Some(1));
        assert_eq!(colors, vec![Rgb::new(0, 0, 0), Rgb::new(2, 0, 0)]);
        assert_eq!(
            remove(&mut colors, 1),
            Some(0),
            "the last one went: select the new last"
        );
        assert_eq!(remove(&mut colors, 0), None, "the only color stays");
        assert_eq!(colors.len(), 1);
        let mut colors = list(3);
        assert_eq!(remove(&mut colors, 3), None, "out of range");
        assert_eq!(colors.len(), 3);
        assert!(!can_remove(&list(1)) && can_remove(&list(2)));
    }

    #[test]
    fn move_to_shifts_the_ones_between() {
        let mut colors = list(4);
        let r = |i: u8| Rgb::new(i, 0, 0);
        assert!(move_to(&mut colors, 0, 2));
        assert_eq!(colors, vec![r(1), r(2), r(0), r(3)]);
        assert!(move_to(&mut colors, 3, 0));
        assert_eq!(colors, vec![r(3), r(1), r(2), r(0)]);
        assert!(!move_to(&mut colors, 1, 1));
        assert!(!move_to(&mut colors, 4, 0) && !move_to(&mut colors, 0, 4));
        assert_eq!(colors, vec![r(3), r(1), r(2), r(0)]);
    }

    #[test]
    fn set_and_clamp_stay_inside_the_list() {
        let mut colors = list(2);
        assert!(set(&mut colors, 1, Rgb::WHITE));
        assert!(!set(&mut colors, 1, Rgb::WHITE), "no change");
        assert!(!set(&mut colors, 2, Rgb::WHITE), "no such color");
        assert_eq!(clamp_selected(7, 3), 2);
        assert_eq!(clamp_selected(1, 3), 1);
        assert_eq!(clamp_selected(0, 0), 0);
    }

    #[test]
    fn the_selection_follows_a_move() {
        // The same moves on a list: the selected color must stay the same color.
        for from in 0..4 {
            for to in 0..4 {
                for selected in 0..4 {
                    let mut colors = list(4);
                    let picked = colors[selected];
                    if move_to(&mut colors, from, to) {
                        let at = follow(selected, from, to);
                        assert_eq!(colors[at], picked, "{selected}: {from} -> {to}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_strip_is_open_or_looped() {
        let c = list(3);
        let (a, b, d) = (c[0], c[1], c[2]);
        assert_eq!(strip_pairs(&c, Strip::Open), vec![(a, b), (b, d)]);
        assert_eq!(strip_pairs(&c, Strip::Loop), vec![(a, b), (b, d), (d, a)]);
        assert_eq!(strip_pairs(&list(1), Strip::Open), vec![]);
        assert_eq!(strip_pairs(&list(1), Strip::Loop), vec![(a, a)]);
    }
}
