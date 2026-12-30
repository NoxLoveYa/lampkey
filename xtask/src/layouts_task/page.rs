//! The page with the drawings, twice from the same parts: one file with everything in it to open from disk, and the page
//! of the project site, which loads its data. `keyboards.html` here is the frame; the drawing is `site/js/keyboards.js`,
//! the look `site/css/keyboards.css`.

use std::{fs, path::Path};

use serde_json::{Value, json};

use super::{Checked, Level, Res};

const FRAME: &str = include_str!("keyboards.html");

/// What the page draws. A key is `[id, label, x, y, w, h, row, column]`.
fn value(checked: &Checked) -> Value {
    let layouts: Vec<Value> = checked
        .boards
        .iter()
        .map(|b| {
            let l = &b.layout;
            let keys: Vec<Value> = l
                .keys
                .iter()
                .map(|k| {
                    // through text, or 0.9 is written as 0.8999999761581421
                    let [x, y, w, h] = k
                        .rect
                        .map(|v| v.to_string().parse::<f64>().unwrap_or_default());
                    json!([
                        k.id.to_string(),
                        k.label,
                        x,
                        y,
                        w,
                        h,
                        k.matrix.0,
                        k.matrix.1
                    ])
                })
                .collect();
            json!({
                "id": l.id,
                "model": l.model,
                "variant": l.variant.label(),
                "verified": l.verified,
                "size": l.size.map(|v| v.to_string().parse::<f64>().unwrap_or_default()),
                "matrix": b.matrix,
                "keys": keys,
            })
        })
        .collect();
    let findings: Vec<Value> = checked
        .findings
        .iter()
        .map(|f| {
            json!({
                "level": f.level.name(),
                "layout": f.layout,
                "keys": f.keys,
                "text": f.text,
                "reason": f.reason,
            })
        })
        .collect();
    json!({ "layouts": layouts, "findings": findings })
}

pub fn data(checked: &Checked) -> String {
    value(checked).to_string()
}

/// The page of the site. The navigation, its signs and the footer are those of the other pages, out of `template.html`.
pub fn for_site(root: &Path, checked: &Checked) -> Res<String> {
    let template = fs::read_to_string(root.join("site/template.html"))?.replace("\r\n", "\n");
    let part = |start: &str, end: &str| -> Res<&str> {
        let from = template
            .find(start)
            .ok_or_else(|| format!("template.html: no {start}"))?;
        let to = template[from..]
            .find(end)
            .ok_or_else(|| format!("template.html: no {end}"))?;
        Ok(&template[from..from + to + end.len()])
    };
    // nothing on this page moves by itself
    let toggle = part(
        "<button class=\"cap cap--icon\" id=\"motion-toggle\"",
        "</button>",
    )?;
    let nav = part("<header class=\"nav\">", "</header>")?.replace(toggle, "");
    let models: std::collections::BTreeSet<&str> = checked
        .boards
        .iter()
        .map(|b| b.layout.model.as_str())
        .collect();
    frame(
        "site",
        &[
            ("marks", part("<svg width=\"0\" height=\"0\"", "\n</svg>")?),
            ("nav", &nav),
            ("foot", part("<footer class=\"foot\"", "</footer>")?),
            ("layouts", &checked.boards.len().to_string()),
            ("models", &models.len().to_string()),
        ],
    )
}

/// One file that needs nothing beside it: the styles, the fonts, the script and the data are in it.
pub fn for_disk(root: &Path, checked: &Checked) -> Res<String> {
    let site = root.join("site");
    let read = |name: &str| {
        let path = site.join(name);
        fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
    };
    let mut css = String::new();
    for name in ["css/base.css", "css/controls.css", "css/keyboards.css"] {
        css.push_str(&read(name)?);
    }
    for font in ["hanken-grotesk-latin.woff2", "martian-mono-latin.woff2"] {
        let bytes = fs::read(site.join("fonts").join(font))?;
        css = css.replace(
            &format!("../fonts/{font}"),
            &format!("data:font/woff2;base64,{}", base64(&bytes)),
        );
    }
    // `</script>` in a label would end the script
    let data = data(checked).replace('<', "\\u003c");
    frame(
        "disk",
        &[
            ("css", &css),
            ("js", &read("js/keyboards.js")?),
            ("data", &data),
            ("layouts", &checked.boards.len().to_string()),
            ("errors", &checked.count(Level::Error).to_string()),
            ("oddities", &checked.count(Level::Oddity).to_string()),
        ],
    )
}

/// The frame for one of the two places. The lines from `<!-- for site -->` or `<!-- for disk -->` to `<!-- end -->` go
/// to that one only; `{{name}}` is filled in from `values`.
fn frame(place: &str, values: &[(&str, &str)]) -> Res<String> {
    let mut out = String::new();
    let mut shown = true;
    for line in FRAME.lines() {
        match line.trim() {
            "<!-- end -->" => shown = true,
            mark if mark.starts_with("<!-- for ") => {
                shown = mark == format!("<!-- for {place} -->");
            }
            _ if !shown => {}
            _ => {
                // what is filled in is not searched for further marks
                let mut rest = line;
                while let Some((before, after)) = rest.split_once("{{") {
                    let (name, after) = after.split_once("}}").ok_or("a {{ without its }}")?;
                    let (_, value) = values
                        .iter()
                        .find(|(n, _)| *n == name)
                        .ok_or_else(|| format!("keyboards.html: nothing for {name}"))?;
                    out.push_str(before);
                    out.push_str(value);
                    rest = after;
                }
                out.push_str(rest);
                out.push('\n');
            }
        }
    }
    Ok(out)
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .chain([&0, &0])
            .take(3)
            .fold(0u32, |n, b| n << 8 | u32::from(*b));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(SIGNS[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
