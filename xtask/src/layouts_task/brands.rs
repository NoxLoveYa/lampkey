//! What the layout check has to know about brands: the size of a model's light matrix, and why some boards are the way
//! they are. The only file of the task that names a provider crate: a new brand adds its lines here.

/// `(rows, columns)` of the light matrix of a model, by the name its layouts give; `None` for a model no provider knows.
pub fn matrix_size(model: &str) -> Option<(u8, u8)> {
    provider_wooting::models::all()
        .iter()
        .find(|m| m.name == model)
        .map(|m| (m.max_rows, m.max_cols))
}

/// A finding that has been looked at and is right as it is. It stays on the list, with its reason.
pub struct Known {
    /// The layout ids it is about start with this.
    pub layouts: &'static str,
    /// The name of the check that finds it, the second argument of `Finding::new`.
    pub check: &'static str,
    /// One of the keys it names; empty for any.
    pub key: &'static str,
    pub reason: &'static str,
}

pub const KNOWN: &[Known] = &[
    Known {
        layouts: "wooting/two-he",
        check: "sibling",
        key: "ContextMenu",
        reason: "Wooting's picture of the Two HE shows a Menu cap there. The One and the Two have a Windows key.",
    },
    Known {
        layouts: "wooting/60he-v2-",
        check: "sibling",
        key: "Space.3",
        reason: "Nobody has published how many lights this bar has. It stays at five until someone checks a board.",
    },
    Known {
        layouts: "wooting/uwu",
        check: "light",
        key: "",
        reason: "The light bar around the case. The drawing shows the order of its lights, not their real places.",
    },
];

/// The reason on file for a finding.
pub fn reason(layout: &str, check: &str, keys: &[String]) -> Option<&'static str> {
    KNOWN
        .iter()
        .find(|k| {
            layout.starts_with(k.layouts)
                && check == k.check
                && (k.key.is_empty() || keys.iter().any(|key| key == k.key))
        })
        .map(|k| k.reason)
}
