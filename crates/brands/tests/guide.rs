//! The sample brand of docs/ADDING-A-BRAND.md. Its files in `guide/` are built and held to the rules here, as a
//! brand's crate is, and the page has to show them as they are.

#[path = "guide/lib.rs"]
mod acme;

use led_core::Layout;

const PAGE: &str = include_str!("../../../docs/ADDING-A-BRAND.md");
const LAYOUT: &str = include_str!("guide/p6-ansi.json");

#[test]
fn the_page_shows_the_sample_as_it_is_built() {
    let page = PAGE.replace("\r\n", "\n");
    for (file, language, text) in [
        ("lib.rs", "rust", include_str!("guide/lib.rs")),
        ("packet.rs", "rust", include_str!("guide/packet.rs")),
        ("tests.rs", "rust", include_str!("guide/tests.rs")),
        ("p6-ansi.json", "json", LAYOUT),
    ] {
        let block = format!("```{language}\n{}```\n", text.replace("\r\n", "\n"));
        assert!(
            page.contains(&block),
            "docs/ADDING-A-BRAND.md does not show crates/brands/tests/guide/{file} as it is"
        );
    }
}

#[test]
fn the_sample_layout_fits_the_sample_brand() {
    let layout = Layout::from_json(LAYOUT).unwrap();
    assert_eq!(layout.id, "acme/p6-ansi");
    let matrix = acme::factory().matrix_size(&layout.model);
    let (rows, columns) = matrix.expect("the brand knows the model of its file");
    layout.validate(rows, columns).unwrap();
}
