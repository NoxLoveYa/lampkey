//! The module's exports, all `ls_*`. No `unsafe`: text goes in through buffers this module owns
//! (`ls_alloc`, then JS writes into wasm memory at the returned address), and every pointer that
//! comes out (`ls_render`, `ls_error_ptr`) is read by JS before the next call into the module.
//!
//! Handles are 1-based slots; `0` means "none" or "failed" (read the text with `ls_error_ptr`).

use std::cell::RefCell;

use crate::preview::{Preview, parse_preset};

#[derive(Default)]
struct State {
    /// Text buffers handed to JS, found again by address. A buffer's heap block never moves.
    buffers: Vec<Vec<u8>>,
    previews: Vec<Option<Preview>>,
    error: String,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

impl State {
    /// The first `len` bytes of the buffer at `ptr` as text.
    fn text(&self, ptr: *const u8, len: u32) -> Result<&str, String> {
        let buf = self
            .buffers
            .iter()
            .find(|b| std::ptr::eq(b.as_ptr(), ptr))
            .ok_or("unknown text buffer")?;
        let bytes = buf
            .get(..len as usize)
            .ok_or("text longer than its buffer")?;
        std::str::from_utf8(bytes).map_err(|_| "text is not valid UTF-8".to_string())
    }

    fn preview(&mut self, handle: u32) -> Option<&mut Preview> {
        let slot = (handle as usize).checked_sub(1)?;
        self.previews.get_mut(slot)?.as_mut()
    }
}

/// A zeroed buffer of `len` bytes (at least 1) for JS to fill; free it with `ls_free`.
#[unsafe(no_mangle)]
pub extern "C" fn ls_alloc(len: u32) -> *const u8 {
    with(|s| {
        s.buffers.push(vec![0; (len as usize).max(1)]);
        s.buffers.last().map_or(std::ptr::null(), |b| b.as_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ls_free(ptr: *const u8) {
    with(|s| s.buffers.retain(|b| !std::ptr::eq(b.as_ptr(), ptr)));
}

/// Start of the last error's UTF-8 text; valid until the next call that can fail.
#[unsafe(no_mangle)]
pub extern "C" fn ls_error_ptr() -> *const u8 {
    with(|s| s.error.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn ls_error_len() -> u32 {
    with(|s| s.error.len() as u32)
}

/// 0 when the preset file is valid, 1 when not (the error is set).
#[unsafe(no_mangle)]
pub extern "C" fn ls_validate(preset: *const u8, preset_len: u32) -> u32 {
    with(|s| {
        match s
            .text(preset, preset_len)
            .and_then(|t| parse_preset(t).map(drop))
        {
            Ok(()) => 0,
            Err(e) => {
                s.error = e;
                1
            }
        }
    })
}

/// A new preview of the preset on the layout, or 0 (the error is set).
#[unsafe(no_mangle)]
pub extern "C" fn ls_create(
    preset: *const u8,
    preset_len: u32,
    layout: *const u8,
    layout_len: u32,
) -> u32 {
    create(preset, preset_len, layout, layout_len, None)
}

/// Like `ls_create`, with the layout file of the board the preset was made on: its painted keys are fitted
/// to `layout` (the app's key mapping with "Fill new keys" on).
#[unsafe(no_mangle)]
pub extern "C" fn ls_create_fitted(
    preset: *const u8,
    preset_len: u32,
    layout: *const u8,
    layout_len: u32,
    source: *const u8,
    source_len: u32,
) -> u32 {
    create(
        preset,
        preset_len,
        layout,
        layout_len,
        Some((source, source_len)),
    )
}

fn create(
    preset: *const u8,
    preset_len: u32,
    layout: *const u8,
    layout_len: u32,
    source: Option<(*const u8, u32)>,
) -> u32 {
    with(|s| {
        let made = (|| {
            let source = source.map(|(p, n)| s.text(p, n)).transpose()?;
            Preview::new_fitted(
                s.text(preset, preset_len)?,
                s.text(layout, layout_len)?,
                source,
            )
        })();
        match made {
            Ok(preview) => {
                let slot = s.previews.iter().position(Option::is_none);
                let slot = slot.unwrap_or_else(|| {
                    s.previews.push(None);
                    s.previews.len() - 1
                });
                s.previews[slot] = Some(preview);
                slot as u32 + 1
            }
            Err(e) => {
                s.error = e;
                0
            }
        }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ls_key_count(handle: u32) -> u32 {
    with(|s| s.preview(handle).map_or(0, |p| p.key_count() as u32))
}

/// 1 when a layer reacts to key presses.
#[unsafe(no_mangle)]
pub extern "C" fn ls_needs_input(handle: u32) -> u32 {
    with(|s| s.preview(handle).map_or(0, |p| u32::from(p.needs_input())))
}

#[unsafe(no_mangle)]
pub extern "C" fn ls_press(handle: u32, key_index: u32, down: u32) {
    with(|s| {
        if let Some(p) = s.preview(handle) {
            p.press(key_index as usize, down != 0);
        }
    });
}

/// Renders at `t_ms` and returns the address of `ls_key_count` RGB triples, valid until the next
/// render of this preview (null for an unknown handle).
#[unsafe(no_mangle)]
pub extern "C" fn ls_render(handle: u32, t_ms: f64) -> *const u8 {
    with(|s| {
        s.preview(handle)
            .map_or(std::ptr::null(), |p| p.render(t_ms).as_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn ls_destroy(handle: u32) {
    with(|s| {
        if let Some(slot) = (handle as usize)
            .checked_sub(1)
            .and_then(|i| s.previews.get_mut(i))
        {
            *slot = None;
        }
    });
}
