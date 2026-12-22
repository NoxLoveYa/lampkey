//! One preset on one layout, rendered the way the app's engine does: compositor, then profile
//! brightness. Pure Rust and safe, so it is tested natively; `abi.rs` only wraps it.

use std::{collections::BTreeSet, time::Duration};

use effects::{Compositor, KeyGrid, scale_brightness};
use led_core::{
    KeyEvent, KeyId, KeyState, Layer, Layout, Profile, ProfileId,
    preset::used_keys,
    preset_map::{ResolveOptions, apply_map, resolve},
    profile_file::ProfileFile,
};

/// Key events kept between two renders. A page that never renders must not grow without bound.
const MAX_PENDING: usize = 1024;

/// The latest time a render takes (about 35 000 years): the effects add small steps to the time
/// and a `Duration` that overflows panics.
const MAX_TIME: Duration = Duration::from_secs(1 << 40);

/// Parses and validates a preset file (a profile file plus extra fields, which are ignored) with
/// the app's own checks. The error is the app's wording.
pub fn parse_preset(text: &str) -> Result<Profile, String> {
    let id = ProfileId::new("preview").map_err(|e| e.to_string())?;
    ProfileFile::parse(id, text).map_err(|e| e.to_string())
}

/// Parses a layout file (`crates/provider-wooting/layouts/**.json`) and checks it as a layout.
pub fn parse_layout(text: &str) -> Result<Layout, String> {
    let layout = Layout::from_json(text).map_err(|e| e.to_string())?;
    // The matrix size belongs to a device; the preview has none, so any cell passes.
    layout
        .validate(u8::MAX, u8::MAX)
        .map_err(|e| e.to_string())?;
    Ok(layout)
}

pub struct Preview {
    compositor: Compositor,
    grid: KeyGrid,
    keys: Vec<KeyId>,
    brightness: f32,
    /// The page's time at the last render: `dt` counts from it.
    last_t: Duration,
    /// The time the effects see, which never goes back: the sum of every `dt`. Presses are stamped with it.
    clock: Duration,
    pending: Vec<KeyEvent>,
    /// `keys.len() * 3` bytes, rewritten by every render.
    rgb: Vec<u8>,
}

/// The preset's Paint keys and masks fitted from the board it was made on to `target`, the way the app
/// adds a preset (`docs/PRESETS.md` §5.2, "Fill new keys" on): same names stay, a missing key goes to
/// the free key in its spot, a key the source board lacks copies the key in its spot (`SpaceLeft`
/// ← `Space`). Keys with no spot stay in the layers and light nothing.
fn fit(layers: &[Layer], source: &Layout, target: &Layout) -> Result<Vec<Layer>, String> {
    let used = used_keys(layers);
    if used.is_empty() {
        return Ok(layers.to_vec());
    }
    let plan = resolve(source, target, &used, ResolveOptions::default());
    apply_map(layers, &plan.initial_map(), &BTreeSet::new()).map_err(|e| e.to_string())
}

impl Preview {
    pub fn new(preset: &str, layout: &str) -> Result<Self, String> {
        Self::new_fitted(preset, layout, None)
    }

    /// `source` is the layout file of the board the preset was made on: with it, painted and masked keys
    /// are fitted to `layout` (see `fit`); without it they match by name only.
    pub fn new_fitted(preset: &str, layout: &str, source: Option<&str>) -> Result<Self, String> {
        let mut profile = parse_preset(preset)?;
        let layout = parse_layout(layout)?;
        if let Some(source) = source {
            profile.layers = fit(&profile.layers, &parse_layout(source)?, &layout)?;
        }
        let keys: Vec<KeyId> = layout.keys.iter().map(|k| k.id).collect();
        Ok(Self {
            compositor: Compositor::new(&profile.layers),
            grid: KeyGrid::from_layout(&layout),
            brightness: profile.brightness,
            last_t: Duration::ZERO,
            clock: Duration::ZERO,
            pending: Vec::new(),
            rgb: vec![0; keys.len() * 3],
            keys,
        })
    }

    pub fn key_count(&self) -> usize {
        self.keys.len()
    }

    /// True when a layer reads key presses, so the page can invite clicks.
    pub fn needs_input(&self) -> bool {
        self.compositor.needs_input()
    }

    /// Queues a press or release of key `index` (layout key order), stamped with the last render
    /// time. An index outside the layout is ignored.
    pub fn press(&mut self, index: usize, down: bool) {
        let Some(&key) = self.keys.get(index) else {
            return;
        };
        if self.pending.len() >= MAX_PENDING {
            self.pending.remove(0);
        }
        self.pending.push(KeyEvent {
            key,
            state: if down { KeyState::Down } else { KeyState::Up },
            t: self.clock,
        });
    }

    /// One frame at `t_ms` (the page's clock, any origin): `key_count * 3` RGB bytes. Queued
    /// presses are handed to the effects once. A time that is negative or not finite counts as 0;
    /// one beyond `MAX_TIME` counts as `MAX_TIME` (never a panic: a panic in the module leaves it
    /// unusable).
    pub fn render(&mut self, t_ms: f64) -> &[u8] {
        let t = if t_ms.is_finite() && t_ms > 0.0 {
            Duration::try_from_secs_f64(t_ms / 1000.0).map_or(MAX_TIME, |t| t.min(MAX_TIME))
        } else {
            Duration::ZERO
        };
        let dt = t.saturating_sub(self.last_t);
        self.clock = (self.clock + dt).min(MAX_TIME);
        let ctx = self.grid.ctx(self.clock, dt, &self.pending);
        let (mut frame, _next) = self.compositor.render(&ctx);
        self.pending.clear();
        self.last_t = t;
        scale_brightness(&mut frame, self.brightness);
        let bytes = frame.iter().flat_map(|c| [c.r, c.g, c.b]);
        for (out, byte) in self.rgb.iter_mut().zip(bytes) {
            *out = byte;
        }
        &self.rgb
    }
}
