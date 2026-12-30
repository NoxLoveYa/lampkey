//! A picture of a shared preset for the owner: the keys of its layout in the colours of the index thumbnail. It holds
//! numbers and colours only, no text of the issue.

use std::fmt::Write as _;

use led_core::preset::Preset;

use crate::presets_task::{
    frame,
    layouts::{self, REFERENCE_LAYOUT},
};

pub fn svg(preset: &Preset) -> Result<String, String> {
    let id = preset
        .layout
        .as_ref()
        .map_or(REFERENCE_LAYOUT, |l| l.id.as_str());
    let layout = layouts::load(id).ok_or("unknown layout")?;
    let [w, h] = layout.size;
    let (w, h) = (w + 0.5, h + 0.5);
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-0.25 -0.25 {w} {h}\" width=\"{}\" height=\"{}\">\n\
         <rect x=\"-0.25\" y=\"-0.25\" width=\"{w}\" height=\"{h}\" fill=\"#161514\"/>\n",
        w * 48.0,
        h * 48.0,
    );
    for (key, c) in layout.keys.iter().zip(frame::render(preset, &layout)) {
        let [x, y, kw, kh] = key.rect;
        let _ = writeln!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"0.12\" fill=\"#{:02x}{:02x}{:02x}\"/>",
            x + 0.04,
            y + 0.04,
            kw - 0.08,
            kh - 0.08,
            c.r,
            c.g,
            c.b,
        );
    }
    out.push_str("</svg>\n");
    Ok(out)
}
