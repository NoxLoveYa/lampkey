//! The effect trait and what an effect is given and returns.

use std::time::Duration;

use led_core::{Dials, Direction, KeyEvent, KeyId, Layout, Rgb};

/// What an effect is made from: the fields of its [`led_core::EffectSpec`].
pub(crate) struct Params {
    pub colors: Vec<Rgb>,
    pub speed: f32,
    pub direction: Direction,
    /// Its own settings, those of [`led_core::EffectKind::dials`].
    pub dials: Dials,
}

impl Params {
    /// With every dial at its default.
    pub(crate) fn new(colors: Vec<Rgb>, speed: f32, direction: Direction) -> Self {
        Self {
            colors,
            speed,
            direction,
            dials: Dials::default(),
        }
    }
}

/// A color with coverage. An effect leaves keys it does not draw at [`Rgba::CLEAR`], so layers
/// below show through (a paint layer covers only its keys).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgba {
    pub rgb: Rgb,
    /// 0 = transparent, 255 = covers what is below.
    pub a: u8,
}

impl Rgba {
    pub const CLEAR: Rgba = Rgba::new(Rgb::BLACK, 0);

    pub const fn new(rgb: Rgb, a: u8) -> Self {
        Self { rgb, a }
    }

    pub const fn opaque(rgb: Rgb) -> Self {
        Self { rgb, a: 255 }
    }
}

/// When the engine must render this effect again. Times are on the engine clock, the same as
/// [`FrameCtx::t`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Nothing changes until the effect itself changes: no timer.
    Static,
    /// Render again at this time (the engine caps the rate at the profile's fps).
    At(Duration),
    /// Nothing changes until a key event arrives. A reactive effect returns `At` while something
    /// is still fading and `OnInput` when idle.
    OnInput,
}

impl Next {
    /// The combination of two layers: the earliest `At` wins; else `OnInput` if either listens;
    /// else `Static`.
    pub fn merge(self, other: Next) -> Next {
        match (self, other) {
            (Next::At(a), Next::At(b)) => Next::At(a.min(b)),
            (Next::At(a), _) | (_, Next::At(a)) => Next::At(a),
            (Next::OnInput, _) | (_, Next::OnInput) => Next::OnInput,
            (Next::Static, Next::Static) => Next::Static,
        }
    }
}

/// Keys of one layout, in frame order, with their centers. Built once per layout; the engine keeps
/// one per device.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyGrid {
    keys: Vec<KeyId>,
    centers: Vec<[f32; 2]>,
    size: [f32; 2],
}

impl KeyGrid {
    /// Centers in `0.0..=1.0` of the layout size (`[x, y]`), so effects look the same on a 60 %
    /// board and a full-size one.
    pub fn from_layout(layout: &Layout) -> Self {
        let [w, h] = layout.size;
        Self {
            size: layout.size,
            keys: layout.keys.iter().map(|k| k.id).collect(),
            centers: layout
                .keys
                .iter()
                .map(|k| {
                    let [x, y, kw, kh] = k.rect;
                    [(x + kw / 2.0) / w, (y + kh / 2.0) / h]
                })
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The context for one render.
    pub fn ctx<'a>(&'a self, t: Duration, dt: Duration, input: &'a [KeyEvent]) -> FrameCtx<'a> {
        FrameCtx {
            t,
            dt,
            keys: &self.keys,
            centers: &self.centers,
            size: self.size,
            input,
        }
    }
}

/// Everything an effect may read for one frame.
#[derive(Debug, Clone, Copy)]
pub struct FrameCtx<'a> {
    /// Engine clock: time since the daemon's epoch. Wave and breathing are functions of this alone.
    pub t: Duration,
    /// Time since the previous render of this device (zero for the first).
    pub dt: Duration,
    /// Key of each frame slot.
    pub keys: &'a [KeyId],
    /// `[x, y]` center of each slot, each in `0.0..=1.0` of the layout size.
    pub centers: &'a [[f32; 2]],
    /// Layout size in key units (`[width, height]`). Centers times this are distances in key units, so a
    /// ring spreads as a circle, not an ellipse, and moves at the same pace on every board.
    pub size: [f32; 2],
    /// Key presses and releases since the previous render, oldest first. Empty unless an effect
    /// of the compositor `needs_input`.
    pub input: &'a [KeyEvent],
}

/// One effect instance with its own state (ripples in flight, fade levels).
pub trait Effect: Send {
    /// Draws into `out`, one slot per `ctx.keys`. The compositor clears `out` to [`Rgba::CLEAR`]
    /// first, so an effect writes only the keys it draws. Returns when it must run again.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next;

    /// True for effects that read `ctx.input`: the daemon registers Raw Input only while one runs.
    fn needs_input(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn next_merge_picks_earliest_at_then_input_then_static() {
        use Next::*;
        assert_eq!(Static.merge(Static), Static);
        assert_eq!(Static.merge(OnInput), OnInput);
        assert_eq!(OnInput.merge(Static), OnInput);
        assert_eq!(OnInput.merge(OnInput), OnInput);
        assert_eq!(Static.merge(At(ms(5))), At(ms(5)));
        assert_eq!(At(ms(5)).merge(OnInput), At(ms(5)));
        assert_eq!(OnInput.merge(At(ms(5))), At(ms(5)));
        assert_eq!(At(ms(9)).merge(At(ms(5))), At(ms(5)));
        assert_eq!(At(ms(5)).merge(At(ms(9))), At(ms(5)));
    }

    #[test]
    fn grid_centers_are_normalized_to_the_layout() {
        let layout = Layout::generic_grid(2, 4);
        let grid = KeyGrid::from_layout(&layout);
        assert_eq!(grid.len(), 8);
        assert!(!grid.is_empty());
        let ctx = grid.ctx(ms(1), ms(1), &[]);
        assert_eq!(ctx.keys[3], KeyId::Grid(3));
        assert!(
            ctx.centers
                .iter()
                .all(|c| c.iter().all(|v| (0.0..=1.0).contains(v)))
        );
        // Row-major, so x grows along a row and y along a column.
        assert!(ctx.centers[0][0] < ctx.centers[3][0]);
        assert!(ctx.centers[0][1] < ctx.centers[4][1]);
        assert_eq!(ctx.centers[0][0], ctx.centers[4][0]);
    }

    #[test]
    fn rgba_helpers() {
        assert_eq!(Rgba::default(), Rgba::CLEAR);
        assert_eq!(Rgba::opaque(Rgb::WHITE).a, 255);
    }
}
