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

    /// The picture at `t`, the time since any fixed start. It loops every 2 to 3 seconds, and one at [`STILL`] is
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
        let down = self.player.pressed(t);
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

    #[test]
    fn a_typing_card_is_never_without_an_answer() {
        let layout = test_layout("60he-plus-ansi");
        let ground = Rgb::new(44, 44, 48);
        let size = (190, 92);
        let mut dark = Vec::new();
        for e in crate::effect_list::all() {
            if !e.kind.needs_input() {
                continue;
            }
            let mut layer = demo_layer(e.kind);
            let card = crate::effect_list::card(&layer.effect);
            if let Some(speed) = card.speed {
                crate::layer_view::set_speed(&mut layer.effect, speed);
            }
            let framing = if card.close {
                Framing::CloseUp(Crop::Letters)
            } else {
                Framing::Full
            };
            let place = match framing {
                Framing::Full => Place::fit(layout.size, size, 8.0, f32::MAX),
                Framing::CloseUp(crop) => Place::close_up(layout.size, size, crop),
            };
            let layers = [
                layer,
                led_core::Layer::new(led_core::EffectSpec::solid(ground)),
            ];
            let mut c = Cover::new(
                &layout,
                &layers,
                size,
                framing,
                Style::card(true, 1.0, 12.0),
            );
            // From the still picture, where a card starts, over two loops.
            let mut silent = Vec::new();
            for t in (1100..7000).step_by(50) {
                let colors = c.player.colors_at(Duration::from_millis(t));
                let answers = (layout.keys.iter().zip(&colors))
                    .filter(|(key, color)| {
                        let [x, y, w, h] = key.rect;
                        let x = place.x as f32 + (x + w / 2.0) * place.unit as f32;
                        let y = place.y as f32 + (y + h / 2.0) * place.unit as f32;
                        let seen = (0.0..190.0).contains(&x) && (0.0..92.0).contains(&y);
                        let off = [
                            color.r.abs_diff(ground.r),
                            color.g.abs_diff(ground.g),
                            color.b.abs_diff(ground.b),
                        ];
                        seen && off.into_iter().max() > Some(40)
                    })
                    .count();
                if answers < 2 {
                    silent.push((t, answers));
                }
            }
            if !silent.is_empty() {
                dark.push(format!("{}: (ms, keys) {silent:?}", e.id));
            }
        }
        assert!(dark.is_empty(), "no answer: {dark:#?}");
    }
}
