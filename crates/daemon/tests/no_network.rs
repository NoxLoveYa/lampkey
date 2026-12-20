//! The daemon code path never builds `Http`: `catalog` is linked without its `download` feature, so the dependency
//! tree of `-p daemon` has no HTTP client. This reads the graph only; CI compiles it with
//! `cargo check -p daemon --all-targets` (run alone, so no other crate switches the feature on).
//! The `led-setter` exe also contains the GUI, which has `Http`: the claim is about the daemon's code, not the file.

use std::process::Command;

#[test]
fn the_daemon_depends_on_no_network_crate() {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .args(["tree", "-p", "daemon", "-e", "features", "--offline"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo runs");
    assert!(
        out.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let tree = String::from_utf8_lossy(&out.stdout);
    assert!(tree.contains("catalog"), "the tree lists the catalog crate");
    for name in ["ureq", "rustls", "native-tls", "hyper", "reqwest", "webpki"] {
        for kind in ["v", "feature"] {
            assert!(
                !tree.contains(&format!("{name} {kind}")),
                "the daemon's tree contains {name}:\n{tree}"
            );
        }
    }
}
