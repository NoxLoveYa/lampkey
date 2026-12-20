//! The list that ships in the app.

use led_core::{
    switch_index::{Index, IndexEntry},
    switches::Status,
};

fn entry(
    id: &str,
    name: &str,
    maker: &str,
    housing: &str,
    gains: Option<[f32; 3]>,
    status: Status,
) -> IndexEntry {
    IndexEntry {
        id: id.into(),
        name: name.into(),
        maker: maker.into(),
        housing: housing.into(),
        wootility: None,
        gains,
        status,
        n: usize::from(gains.is_some()),
    }
}

// shortcut: replaced by led_core::switches::builtin_index() at merge (the `switches/` data branch).
pub fn builtin_index() -> Index {
    Index::new(
        "2026-12-20T10:12:00Z".into(),
        "0".repeat(40),
        vec![
            entry(
                "gateron/magnetic-jade",
                "Magnetic Jade",
                "Gateron",
                "PC top, nylon bottom (turquoise)",
                None,
                Status::Unmeasured,
            ),
            entry(
                "gateron/magnetic-jade-pro",
                "Magnetic Jade Pro",
                "Gateron",
                "PC top, PA66 bottom, light diffuser",
                None,
                Status::Unmeasured,
            ),
            entry(
                "wooting/lekker-l60",
                "Lekker L60",
                "Wooting",
                "Clear polycarbonate top and bottom",
                Some([1.0, 0.94, 0.9]),
                Status::Unverified,
            ),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stand_in_list_is_a_valid_index() {
        builtin_index().validate().unwrap();
    }
}
