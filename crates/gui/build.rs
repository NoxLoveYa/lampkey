fn main() {
    // Fixed dark widget style for the stock widgets (AboutSlint); our own elements use ui/tokens.slint.
    let config = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/main.slint", config).expect("slint compile failed");
}
