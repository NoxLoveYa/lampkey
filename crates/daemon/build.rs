//! `LED_SETTER_COMMIT`, the commit a build was made from, for reports: CI's `GITHUB_SHA`, else what git says. A
//! build from neither has none.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}

fn main() {
    println!("cargo::rerun-if-env-changed=GITHUB_SHA");
    // The log of `HEAD` grows with every commit and checkout.
    let log = git(&["rev-parse", "--git-path", "logs/HEAD"]);
    match log.filter(|path| std::path::Path::new(path).exists()) {
        Some(path) => println!("cargo::rerun-if-changed={path}"),
        None => println!("cargo::rerun-if-changed=build.rs"),
    }
    let commit = std::env::var("GITHUB_SHA")
        .ok()
        .filter(|sha| !sha.is_empty())
        .or_else(|| git(&["rev-parse", "HEAD"]));
    if let Some(commit) = commit {
        println!(
            "cargo::rustc-env=LED_SETTER_COMMIT={}",
            commit.chars().take(10).collect::<String>()
        );
    }
}
