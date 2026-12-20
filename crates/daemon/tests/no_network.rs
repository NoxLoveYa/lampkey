//! The daemon opens no sockets: it links `catalog` without its `download` feature, so no HTTP client is in its tree.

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
