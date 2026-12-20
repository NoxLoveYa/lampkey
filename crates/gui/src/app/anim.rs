//! The pictures that play while someone looks at them: the hovered tile of the add-layer gallery and the selected
//! profile of the Profiles screen. One timer serves both and runs only while one of them is on screen; every other
//! picture is a still drawn once (`thumbs`).

use std::time::{Duration, Instant};

use led_core::{EffectKind, Layer, Layout, ProfileId};
use slint::{Image, TimerMode};

use super::{App, State};
use crate::{Screen, sample, thumbs};

/// About 15 frames a second: a 76 x 34 tile or a thumbnail reads as smooth enough, and each frame is a redraw.
const FRAME: Duration = Duration::from_millis(66);
/// A gallery tile's picture (`docs/LIGHTING.md` §3.6), and the one in a compact window (`PresetsModel.compact`).
pub const TILE_SIZE: (u32, u32) = (132, 44);
pub const TILE_SIZE_COMPACT: (u32, u32) = (118, 36);
/// A profile in the list, and the one in the detail card.
pub const ROW_SIZE: (u32, u32) = (128, 44);
/// The detail card's picture before the card has told its size.
const DETAIL_SIZE: (u32, u32) = (480, 160);

struct Playing<K> {
    key: K,
    player: thumbs::Player,
    since: Instant,
    /// The layout it is drawn on when that is not the selected keyboard's (a preset shown as made).
    layout: Option<Layout>,
}

#[derive(Default)]
pub(crate) struct Anim {
    tile: Option<Playing<usize>>,
    detail: Option<Playing<ProfileId>>,
    /// The preset the Presets view shows, by its key.
    preset: Option<Playing<String>>,
}

impl Anim {
    /// The layout changed under the players: they are rebuilt on the next `update_anim`.
    pub(crate) fn reset(&mut self) {
        self.tile = None;
        self.detail = None;
        self.preset = None;
    }
}

/// Runs `f` on the selected keyboard's layout, or on the sample keyboard when there is none.
pub(crate) fn with_layout<R>(layout: Option<&Layout>, f: impl FnOnce(&Layout) -> R) -> R {
    match layout {
        Some(layout) => f(layout),
        None => f(&sample::ansi_60(false)),
    }
}

/// The layers of profile `id` when the GUI holds them: the active one (as saved) or the one the detail card shows.
pub(crate) fn known_layers<'a>(s: &'a State, id: &ProfileId) -> Option<&'a [Layer]> {
    if s.active.as_ref() == Some(id) {
        return s.draft.as_ref().map(|d| d.saved().layers.as_slice());
    }
    s.detail
        .as_ref()
        .filter(|d| &d.id == id)
        .map(|d| d.layers.as_slice())
}

impl App {
    /// The pixels the detail card's plate shows, so its picture is drawn at that size and copied as is.
    /// The gallery tile's picture size now.
    pub(crate) fn tile_size(&self) -> (u32, u32) {
        let compact = self.with_presets(|m| m.get_compact()).unwrap_or(false);
        if compact {
            TILE_SIZE_COMPACT
        } else {
            TILE_SIZE
        }
    }

    pub(crate) fn detail_size(&self) -> (u32, u32) {
        self.with_model(|m| (m.get_pd_thumb_w(), m.get_pd_thumb_h()))
            .filter(|&(w, h)| w >= 1.0 && h >= 1.0)
            .map_or(DETAIL_SIZE, |(w, h)| {
                (w.round().min(2048.0) as u32, h.round().min(2048.0) as u32)
            })
    }

    /// The gallery's pointer or keyboard moved to a tile (`over`) or left it.
    pub(crate) fn gallery_hover(&self, index: i32, over: bool) {
        let index = index.max(0) as usize;
        {
            let mut s = self.state.borrow_mut();
            if over {
                s.hovered_tile = Some(index);
            } else if s.hovered_tile == Some(index) {
                s.hovered_tile = None;
            }
        }
        self.update_anim();
    }

    /// Starts or stops the timer and the players for what is on screen now. Called whenever the screen, the window,
    /// the gallery, the hovered tile or the selected profile changes.
    pub(crate) fn update_anim(&self) {
        let gallery = self.with_model(|m| m.get_gallery_shown()).unwrap_or(false);
        let (tile, detail, preset) = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let seen = s.window_visible;
            let playing = s.anim.preset.as_ref().map(|p| p.key.clone());
            let preset = if seen {
                s.playing_preset(playing.as_deref())
            } else {
                None
            };
            match &preset {
                Some((_, None)) => {}
                Some((key, Some(stage))) => {
                    s.anim.preset = Some(Playing {
                        key: key.clone(),
                        player: thumbs::Player::new(&stage.layout, &stage.layers),
                        since: Instant::now(),
                        layout: Some(stage.layout.clone()),
                    });
                }
                None => s.anim.preset = None,
            }
            let preset = preset.map(|(key, _)| key);
            // A plain color or paint stays as its still: there is nothing to play, so no timer for it.
            let tile = s.hovered_tile.filter(|&i| {
                seen && gallery
                    && s.screen == Screen::Lighting
                    && EffectKind::ALL
                        .get(i)
                        .is_some_and(|&k| thumbs::moves(&[thumbs::demo_layer(k)]))
            });
            let detail = s.selected_profile.clone().filter(|id| {
                seen && s.screen == Screen::Profiles
                    && known_layers(s, id).is_some_and(thumbs::moves)
            });

            match tile {
                Some(i) if s.anim.tile.as_ref().map(|p| p.key) != Some(i) => {
                    let layers = [thumbs::demo_layer(EffectKind::ALL[i])];
                    let player =
                        with_layout(s.layout.as_ref(), |l| thumbs::Player::new(l, &layers));
                    s.anim.tile = Some(Playing {
                        key: i,
                        player,
                        since: Instant::now(),
                        layout: None,
                    });
                }
                Some(_) => {}
                None => s.anim.tile = None,
            }
            match &detail {
                Some(id) if s.anim.detail.as_ref().map(|p| &p.key) != Some(id) => {
                    let layers = known_layers(s, id).unwrap_or_default();
                    let player = with_layout(s.layout.as_ref(), |l| thumbs::Player::new(l, layers));
                    s.anim.detail = Some(Playing {
                        key: id.clone(),
                        player,
                        since: Instant::now(),
                        layout: None,
                    });
                }
                Some(_) => {}
                None => s.anim.detail = None,
            }
            (tile, detail, preset)
        };
        if tile.is_none() {
            self.with_model(|m| m.set_gallery_hot(-1));
        }
        if tile.is_none() && detail.is_none() && preset.is_none() {
            self.anim_timer.stop();
            return;
        }
        if !self.anim_timer.running() {
            let weak = self.me.clone();
            self.anim_timer.start(TimerMode::Repeated, FRAME, move || {
                if let Some(app) = weak.upgrade() {
                    app.anim_tick();
                }
            });
        }
        self.anim_tick();
    }

    /// Draws the next frame of every playing picture.
    fn anim_tick(&self) {
        let (dw, dh) = self.detail_size();
        let (tw, th) = self.tile_size();
        let (pw, ph) = self.preset_preview_size();
        let dark = self.preset_preview_dark();
        let (tile, detail, preset): (Option<(usize, Image)>, Option<Image>, Option<Image>) = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let layout = s.layout.as_ref();
            let tile = s.anim.tile.as_mut().map(|p| {
                let colors = p.player.colors_at(p.since.elapsed());
                let image = with_layout(layout, |l| thumbs::draw(l, &colors, tw, th));
                (p.key, image)
            });
            let detail = s.anim.detail.as_mut().map(|p| {
                let colors = p.player.colors_at(p.since.elapsed());
                with_layout(layout, |l| thumbs::draw(l, &colors, dw, dh))
            });
            let preset = s.anim.preset.as_mut().and_then(|p| {
                let colors = p.player.colors_at(p.since.elapsed());
                let on = p.layout.as_ref()?;
                Some(thumbs::draw_keys(on, &colors, pw, ph, dark))
            });
            (tile, detail, preset)
        };
        if let Some(image) = preset {
            self.show_preset_preview(image);
        }
        self.with_model(|m| {
            if let Some((i, image)) = tile {
                m.set_gallery_hot_image(image);
                if m.get_gallery_hot() != i as i32 {
                    m.set_gallery_hot(i as i32);
                }
            }
            if let Some(image) = detail {
                m.set_pd_thumb(image);
            }
        });
    }
}
