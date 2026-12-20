//! Command line: `led-setter [--tray | --gui [--install <provider-id>]]`. No `clap` for a few flags.

#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    /// Run as the tray daemon and open the GUI (or ask the running daemon to), unless `--tray` (autostart).
    Daemon { open_gui: bool },
    /// The GUI process, spawned by the daemon. `install`: open straight on the consent dialog for that vendor SDK
    /// (the tray's "SDK missing" prompt).
    Gui { install: Option<String> },
}

/// What a provider id may hold: the same plain names the catalog accepts.
fn is_provider_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Mode, String> {
    let args: Vec<String> = args.into_iter().collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => Ok(Mode::Daemon { open_gui: true }),
        ["--tray"] => Ok(Mode::Daemon { open_gui: false }),
        ["--gui"] => Ok(Mode::Gui { install: None }),
        ["--gui", "--install", id] if is_provider_id(id) => Ok(Mode::Gui {
            install: Some((*id).to_owned()),
        }),
        _ => Err(format!(
            "unknown arguments {args:?}; usage: led-setter [--tray | --gui [--install <provider-id>]]"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Mode, String> {
        parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn no_args_is_the_daemon() {
        assert_eq!(parse_strs(&[]), Ok(Mode::Daemon { open_gui: true }));
    }

    #[test]
    fn tray_flag_is_the_quiet_daemon() {
        assert_eq!(
            parse_strs(&["--tray"]),
            Ok(Mode::Daemon { open_gui: false })
        );
    }

    #[test]
    fn gui_flag_is_the_gui() {
        assert_eq!(parse_strs(&["--gui"]), Ok(Mode::Gui { install: None }));
    }

    #[test]
    fn gui_install_names_a_provider() {
        assert_eq!(
            parse_strs(&["--gui", "--install", "wooting-rgb"]),
            Ok(Mode::Gui {
                install: Some("wooting-rgb".into())
            })
        );
    }

    #[test]
    fn anything_else_is_an_error() {
        for args in [
            &["--nope"][..],
            &["--gui", "--tray"],
            &["gui"],
            &[""],
            &["--install", "wooting-rgb"],
            &["--gui", "--install"],
            &["--gui", "--install", ""],
            &["--gui", "--install", "../x"],
            &["--gui", "--install", "a b"],
            &["--gui", "--install", "a", "b"],
        ] {
            assert!(parse_strs(args).is_err(), "{args:?}");
        }
    }
}
