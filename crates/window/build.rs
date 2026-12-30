fn main() {
    // Fixed dark widget style for the stock widgets (AboutSlint); our own elements use the kit's (`@nuk`).
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_library_paths(nuk_build::library_paths());
    slint_build::compile_with_config("../gui/ui/main.slint", config).expect("slint compile failed");
}
