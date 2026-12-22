//! The picture of a lighting: a small keyboard on a card, whole or from close up.

use std::time::Duration;

use led_core::{Layer, Layout, Rgb};
use slint::Image;

use super::{Board, Crop, Marks, Place, Style};
use crate::thumbs::{self, Player, STILL};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framing {
    /// The whole keyboard with its light.
    Full,
    CloseUp(Crop),
}

/// A lighting on a card. It costs nothing until it is asked for a picture: ask only for the covers on screen.
pub struct Cover {
    board: Board,
    /// The layout the effects run on.
    stage: Layout,
    layers: Vec<Layer>,
    player: Player,
    /// The colours of the still picture, once one was asked for.
    still: Option<Vec<Rgb>>,
}

impl Cover {
    /// `size` in physical pixels. `style` is [`Style::card`] in most places.
    pub fn new(
        layout: &Layout,
        layers: &[Layer],
        size: (u32, u32),
        framing: Framing,
        style: Style,
    ) -> Self {
        let place = match framing {
            Framing::Full => {
                let margin = size.0.min(size.1) as f32 * 0.09;
                Place::fit(layout.size, size, margin, f32::MAX)
            }
            Framing::CloseUp(crop) => Place::close_up(layout.size, size, crop),
        };
        let stage = spread(layout, &place);
        Self {
            board: Board::new(layout, place, style),
            player: Player::new(&stage, layers),
            still: None,
            layers: layers.to_vec(),
            stage,
        }
    }

    /// True when the lighting changes over time. The cover of one that does not needs [`Cover::still`] once.
    pub fn moves(&self) -> bool {
        thumbs::moves(&self.layers)
    }

    pub fn still(&mut self) -> Image {
        // A player of its own: an animated cover goes on where it was.
        self.press(STILL);
        let colors = self
            .still
            .get_or_insert_with(|| Player::new(&self.stage, &self.layers).colors_at(STILL));
        self.board.draw(colors)
    }

    /// The picture at `t`, the time since any fixed start. It loops every 2.5 seconds, and one at [`STILL`] is
    /// the still picture.
    pub fn frame(&mut self, t: Duration) -> Image {
        if !self.moves() {
            return self.still();
        }
        let colors = self.player.colors_at(t);
        self.press(t);
        self.board.draw(&colors)
    }

    /// Shows the keys down that the lighting answers to at `t`.
    fn press(&mut self, t: Duration) {
        let down = thumbs::pressed(&self.stage, &self.layers, t);
        self.board.set_marks(Marks {
            down,
            ..Marks::default()
        });
    }

    /// Colours instead of a lighting, one per key: a profile that is not loaded yet.
    pub fn colors(&mut self, colors: &[Rgb]) -> Image {
        self.board.draw(colors)
    }
}

/// `layout` with its keys moved so that the ones in the picture fill its width: a wave shows whole in a close-up.
fn spread(layout: &Layout, place: &Place) -> Layout {
    let [w, _] = layout.size;
    let from = place.to_units(0.0, 0.0).0.max(0.0);
    let to = place.to_units(place.width as f32, 0.0).0.min(w);
    let mut stage = layout.clone();
    if from < to {
        for key in &mut stage.keys {
            let half = key.rect[2] / 2.0;
            let middle = (key.rect[0] + half - from) / (to - from);
            key.rect[0] = middle.clamp(0.0, 1.0) * w - half;
        }
    }
    stage
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{draw::test_layout, thumbs::demo_layer};
    use led_core::EffectKind;

    const SIZE: (u32, u32) = (326, 178);

    fn cover(kind: EffectKind, framing: Framing) -> Cover {
        let layout = test_layout("60he-plus-ansi");
        let layers = [demo_layer(kind)];
        Cover::new(
            &layout,
            &layers,
            SIZE,
            framing,
            Style::card(true, 1.0, 12.0),
        )
    }

    #[test]
    fn a_still_lighting_gives_one_image_for_ever() {
        let mut c = cover(EffectKind::Static, Framing::Full);
        assert!(!c.moves());
        let first = c.still();
        assert_eq!((first.size().width, first.size().height), SIZE);
        assert!((1..5).all(|i| c.frame(Duration::from_millis(i * 70)) == first));
    }

    #[test]
    fn a_wave_moves_and_a_still_of_it_does_not_disturb_it() {
        for framing in [Framing::Full, Framing::CloseUp(Crop::Letters)] {
            let mut c = cover(EffectKind::Wave, framing);
            assert!(c.moves());
            let a = c.frame(Duration::from_millis(100));
            let b = c.frame(Duration::from_millis(170));
            assert!(a != b);
            c.still();
            let again = c.frame(Duration::from_millis(170)).to_rgb8().unwrap();
            assert_eq!(again.as_bytes(), b.to_rgb8().unwrap().as_bytes());
        }
    }

    #[test]
    fn a_close_up_shows_the_whole_look() {
        let layout = test_layout("80he-ansi");
        let place = Place::close_up(layout.size, SIZE, Crop::TopLeft);
        let stage = spread(&layout, &place);
        let (_, right) = (0, place.to_units(SIZE.0 as f32, 0.0).0);
        for (key, moved) in layout.keys.iter().zip(&stage.keys) {
            let middle = |r: [f32; 4]| r[0] + r[2] / 2.0;
            let (at, now) = (middle(key.rect), middle(moved.rect));
            assert!((now - (at / right).min(1.0) * layout.size[0]).abs() < 0.01);
        }
    }
}
