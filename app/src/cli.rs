//! Command line: `led-setter [--tray | --gui]`. No `clap` for two flags.

#[derive(Debug, PartialEq, Eq)]
pub enum Mode {
    /// Run as the tray daemon. If one already runs, ask it to open the GUI unless `--tray`.
    Daemon { open_gui_if_running: bool },
    /// The GUI process, spawned by the daemon.
    Gui,
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Mode, String> {
    let args: Vec<String> = args.into_iter().collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => Ok(Mode::Daemon {
            open_gui_if_running: true,
        }),
        ["--tray"] => Ok(Mode::Daemon {
            open_gui_if_running: false,
        }),
        ["--gui"] => Ok(Mode::Gui),
        _ => Err(format!(
            "unknown arguments {args:?}; usage: led-setter [--tray | --gui]"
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
        assert_eq!(
            parse_strs(&[]),
            Ok(Mode::Daemon {
                open_gui_if_running: true
            })
        );
    }

    #[test]
    fn tray_flag_is_the_quiet_daemon() {
        assert_eq!(
            parse_strs(&["--tray"]),
            Ok(Mode::Daemon {
                open_gui_if_running: false
            })
        );
    }

    #[test]
    fn gui_flag_is_the_gui() {
        assert_eq!(parse_strs(&["--gui"]), Ok(Mode::Gui));
    }

    #[test]
    fn anything_else_is_an_error() {
        for args in [&["--nope"][..], &["--gui", "--tray"], &["gui"], &[""]] {
            assert!(parse_strs(args).is_err(), "{args:?}");
        }
    }
}
