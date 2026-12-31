//! The code `slint-build` makes of `crates/gui/ui`, and nothing else: a crate of its own, because it is most of the
//! exe and built for size, while the code of `gui` that draws every frame is built for speed (`Cargo.toml` of the
//! workspace). `gui` gives all of it on, so everything else names it there.

slint::include_modules!();

/// The window as the kit sees it (`nuk::Glue`).
mod glue {
    // The theme and reduced motion the kit reads go to a global nothing reads: `ui/tokens.slint`.
    use crate::{Frame, KitTokens as Tokens, MainWindow, ResizeEdge, Shell};

    nuk::glue!(MainWindow);
}
