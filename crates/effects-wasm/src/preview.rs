//! One preset on one layout, rendered the way the app's engine does: compositor, then profile
//! brightness. Pure Rust and safe, so it is tested natively; `abi.rs` only wraps it.

use std::time::Duration;

use effects::{Compositor, KeyGrid, scale_brightness};
use led_core::{
    KeyDef, KeyEvent, KeyId, KeyState, Layout, Profile, ProfileId, profile_file::ProfileFile,
};

/// Key events kept between two renders. A page that never renders must not grow without bound.
const MAX_PENDING: usize = 1024;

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
    /// Time of the last render: presses are stamped with it and `dt` counts from it.
    last_t: Duration,
    pending: Vec<KeyEvent>,
    /// `keys.len() * 3` bytes, rewritten by every render.
    rgb: Vec<u8>,
}

impl Preview {
    pub fn new(preset: &str, layout: &str) -> Result<Self, String> {
        let profile = parse_preset(preset)?;
        let layout = parse_layout(layout)?;
        let keys: Vec<KeyId> = layout.keys.iter().map(|k| k.id).collect();
        Ok(Self {
            compositor: Compositor::new(&profile.layers),
            grid: KeyGrid::from_layout(&layout),
            brightness: profile.brightness,
            last_t: Duration::ZERO,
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

    /// Index of the key whose centre is nearest the layout's centre (the first on a tie): the
    /// key the site presses for a reactive preview.
    pub fn centre_key(layout: &Layout) -> usize {
        let [w, h] = layout.size;
        let dist = |k: &KeyDef| {
            let [x, y, kw, kh] = k.rect;
            (x + kw / 2.0 - w / 2.0).powi(2) + (y + kh / 2.0 - h / 2.0).powi(2)
        };
        let mut best = (0, f32::INFINITY);
        for (i, k) in layout.keys.iter().enumerate() {
            let d = dist(k);
            if d < best.1 {
                best = (i, d);
            }
        }
        best.0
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
            t: self.last_t,
        });
    }

    /// One frame at `t_ms` (the page's clock, any origin): `key_count * 3` RGB bytes. Queued
    /// presses are handed to the effects once. A time that is negative or not finite counts as 0.
    pub fn render(&mut self, t_ms: f64) -> &[u8] {
        let t = if t_ms.is_finite() && t_ms > 0.0 {
            Duration::from_secs_f64(t_ms / 1000.0)
        } else {
            Duration::ZERO
        };
        let dt = t.saturating_sub(self.last_t);
        let ctx = self.grid.ctx(t, dt, &self.pending);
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
