use std::{env, fs, io::Write, path::Path};

use flate2::{Compression, write::DeflateEncoder};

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
    let out = Path::new(&out);
    fs::write(out.join("nuk_slint.rs"), test_macro).expect("write the macro");

    // The licences go into the program deflated (src/app/settings/licences.rs).
    let notices = "../../THIRD-PARTY.md";
    println!("cargo::rerun-if-changed={notices}");
    let mut packer = DeflateEncoder::new(Vec::new(), Compression::best());
    packer
        .write_all(&fs::read(notices).expect("read THIRD-PARTY.md"))
        .expect("deflate into memory");
    let packed = packer.finish().expect("deflate into memory");
    fs::write(out.join("third-party.deflate"), packed).expect("write the packed licences");
}
