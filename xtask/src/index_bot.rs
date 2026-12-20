//! What the `index` command of `presets` and `switches` has in common: the options, the time stamp and commit
//! of a new index, and the rule that an index whose entries did not change is not rewritten.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use led_core::index_file::utc_timestamp;

/// Header values of an index that is built only to be measured or compared, never written. They have the
/// length of the real ones.
pub const PLACEHOLDER_TIME: &str = "2000-01-01T00:00:00Z";
pub const PLACEHOLDER_COMMIT: &str = "0000000000000000000000000000000000000000";

/// `[--dir DIR] [--check] [--commit SHA] [--generated TIMESTAMP]`.
#[derive(Debug, Default)]
pub struct Options {
    pub dir: Option<PathBuf>,
    pub check_only: bool,
    pub commit: Option<String>,
    pub generated: Option<String>,
}

impl Options {
    /// `usage` is appended to the message of a bad option.
    pub fn parse(args: &[String], usage: &str) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .cloned()
                    .ok_or(format!("{arg} needs a value\n{usage}"))
            };
            match arg.as_str() {
                "--dir" => options.dir = Some(value()?.into()),
                "--commit" => options.commit = Some(value()?),
                "--generated" => options.generated = Some(value()?),
                "--check" => options.check_only = true,
                _ => return Err(format!("unknown option {arg}\n{usage}")),
            }
        }
        Ok(options)
    }

    /// `--dir`, else the folder `name` of the repository.
    pub fn dir_or(&self, name: &str) -> PathBuf {
        self.dir
            .clone()
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name))
    }

    /// `(generated, commit)` of a new index: the options, else now and the HEAD of the repository holding `dir`.
    /// Placeholders with `--check`, which writes nothing.
    pub fn stamp(&self, dir: &Path) -> Result<(String, String), String> {
        if self.check_only {
            return Ok((PLACEHOLDER_TIME.into(), PLACEHOLDER_COMMIT.into()));
        }
        let generated = match &self.generated {
            Some(g) => g.clone(),
            None => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(|e| e.to_string())?;
                utc_timestamp(now.as_secs())
            }
        };
        let commit = match &self.commit {
            Some(c) => c.clone(),
            None => git_head(dir)?,
        };
        Ok((generated, commit))
    }
}

/// The index to write: `None` when the entries did not change (`generated` and `commit` do not count), else
/// `build(generated, commit)` from `stamp`, which runs only when there is something to write.
pub fn stamped<I>(
    unchanged: bool,
    stamp: impl FnOnce() -> Result<(String, String), String>,
    build: impl FnOnce(String, String) -> I,
) -> Result<Option<I>, String> {
    if unchanged {
        return Ok(None);
    }
    let (generated, commit) = stamp()?;
    Ok(Some(build(generated, commit)))
}

fn git_head(dir: &Path) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|e| format!("git: {e} (pass --commit SHA)"))?;
    if !out.status.success() {
        return Err("git rev-parse HEAD failed (pass --commit SHA)".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn options() {
        let o = Options::parse(
            &args(&["--dir", "x", "--check", "--commit", "c", "--generated", "g"]),
            "usage",
        )
        .unwrap();
        assert_eq!(o.dir.as_deref(), Some(Path::new("x")));
        assert!(o.check_only);
        assert_eq!(
            (o.commit.as_deref(), o.generated.as_deref()),
            (Some("c"), Some("g"))
        );
        assert_eq!(o.dir_or("presets"), Path::new("x"));
        assert!(Options::default().dir_or("presets").ends_with("presets"));

        let err = Options::parse(&args(&["--dir"]), "usage: u").unwrap_err();
        assert_eq!(err, "--dir needs a value\nusage: u");
        let err = Options::parse(&args(&["--nope"]), "usage: u").unwrap_err();
        assert_eq!(err, "unknown option --nope\nusage: u");
    }

    #[test]
    fn a_stamp_comes_from_the_options_and_never_from_git_when_checking() {
        let fixed = Options {
            commit: Some("c".into()),
            generated: Some("g".into()),
            ..Options::default()
        };
        assert_eq!(
            fixed.stamp(Path::new("none")).unwrap(),
            ("g".into(), "c".into())
        );
        let check = Options {
            check_only: true,
            ..Options::default()
        };
        assert_eq!(
            check.stamp(Path::new("none")).unwrap(),
            (PLACEHOLDER_TIME.into(), PLACEHOLDER_COMMIT.into())
        );
        assert!(utc_timestamp(0).len() == PLACEHOLDER_TIME.len());
    }

    #[test]
    fn nothing_is_stamped_when_nothing_changed() {
        let none: Option<u8> = stamped(true, || panic!("must not run"), |_, _| 1).unwrap();
        assert_eq!(none, None);
        let some = stamped(
            false,
            || Ok(("g".into(), "c".into())),
            |g, c| format!("{g}{c}"),
        )
        .unwrap();
        assert_eq!(some.as_deref(), Some("gc"));
        assert!(stamped(false, || Err("e".into()), |_, _| 1).is_err());
    }
}
