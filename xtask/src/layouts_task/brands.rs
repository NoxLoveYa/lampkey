//! What the layout check asks the brands: the size of a model's light matrix, and why some boards are the way they are.
//! Each brand's factory tells both of its own.

use ::brands::BRANDS;

/// `(rows, columns)` of the light matrix of a model, by the name its layouts give; `None` for a model no provider knows.
pub fn matrix_size(model: &str) -> Option<(u8, u8)> {
    BRANDS.iter().find_map(|b| b.factory.matrix_size(model))
}

/// The reason on file for a finding, at the brand whose layout it is.
pub fn reason(layout: &str, check: &str, keys: &[String]) -> Option<&'static str> {
    let (folder, _) = layout.split_once('/')?;
    let brand = BRANDS.iter().find(|b| b.id == folder)?;
    let known = brand.factory.known_oddities().iter().find(|k| {
        layout.starts_with(k.layouts)
            && check == k.check
            && (k.key.is_empty() || keys.iter().any(|key| key == k.key))
    });
    known.map(|k| k.reason)
}
