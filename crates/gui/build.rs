use std::{env, fs, path::Path};

fn main() {
    let libraries = nuk_build::library_paths();
    let ui = libraries["nuk"].display().to_string();
    // Fixed dark widget style for the stock widgets (AboutSlint); our own elements use the kit's (`@nuk`).
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_library_paths(libraries);
    slint_build::compile_with_config("ui/main.slint", config).expect("slint compile failed");

    // For the sources that read a file of the kit: the font and the colours of the drawn keyboard.
    println!("cargo::rustc-env=NUK_UI_DIR={ui}");
    // For the Slint in the tests: `slint!` takes a library path only as a literal, and where cargo keeps the kit
    // differs from machine to machine.
    let test_macro = format!(
        r##"macro_rules! nuk_slint {{
    ($($slint:tt)*) => {{
        slint::slint! {{
            #[edition = "1.19"]
            #[library_path(nuk) = r#"{ui}"#]
            $($slint)*
        }}
    }};
}}
"##
    );
    let out = env::var_os("OUT_DIR").expect("cargo sets it");
    fs::write(Path::new(&out).join("nuk_slint.rs"), test_macro).expect("write the macro");
}
