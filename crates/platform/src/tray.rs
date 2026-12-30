//! The tray icon and menu of the daemon, on `nuk_desktop::tray`. Owns the main thread's message loop, which blocks in
//! `GetMessageW` (no polling).
//!
//! The menu is: a disabled status line, one "Install <vendor> support…" item per keyboard SDK that is missing (and
//! "Don't ask again" beside them), `Light on` (a check item), `Looks` (a submenu with one check item per profile, the
//! active one checked), `Open`, `Start with Windows`, `Quit`. The status line, the install items, the light and the
//! profile list come from a [`TrayModel`] that any thread may replace through a [`TrayHandle`].
//! [`TrayHandle::notify`] shows a one-off notification the same way.

use std::{
    io,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard},
};

use nuk_desktop::tray::{Entry, IconImage, Tray, TrayEvent, TrayModel as Shown};

/// Icon resource id set by `winresource` in app/build.rs.
const ICON_RESOURCE: u16 = 1;
/// Menu id prefix of the profile items; the rest is the profile id.
const PROFILE_PREFIX: &str = "profile:";
/// Menu id prefix of the install items; the rest is the provider id.
const INSTALL_PREFIX: &str = "install:";
const STATUS_ID: &str = "status";
const DONT_ASK_ID: &str = "dont-ask-install";
const LIGHT_ID: &str = "light";
const OPEN_ID: &str = "open";
const AUTOSTART_ID: &str = "autostart";
const QUIT_ID: &str = "quit";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    /// Menu "Open" or a left click on the icon.
    Open,
    /// The "Start with Windows" check item was toggled to this state.
    SetAutostart(bool),
    /// The "Light on" check item was toggled to this state.
    SetLight(bool),
    /// A profile of the `Profiles` submenu was chosen (its id from [`TrayProfile::id`]).
    SelectProfile(String),
    /// An "Install <vendor> support…" item, or a click on its notification (the provider id from
    /// [`TrayInstall::provider`] or [`Notice::provider`]).
    Install(String),
    /// "Don't ask again" was chosen.
    DontAskInstall,
    /// "Quit" was chosen. Sent just before the message loop ends; the return value is ignored.
    Quit,
}

pub struct TrayConfig {
    /// Tooltip while the model has no status yet.
    pub tooltip: &'static str,
    /// Initial state of the autostart check item; `None` when autostart is unavailable (the item is then
    /// shown unchecked and disabled).
    pub autostart: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayProfile {
    pub id: String,
    pub name: String,
}

/// A menu item that starts the install of one vendor SDK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayInstall {
    /// Provider id, sent back in [`TrayCommand::Install`].
    pub provider: String,
    /// Item text, such as "Install Wooting support…".
    pub label: String,
}

/// What the tray shows besides its fixed items.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrayModel {
    /// First menu line (disabled) and the tooltip, such as "Wooting 60HE+ · Gaming". Empty: the config's tooltip.
    pub status: String,
    pub profiles: Vec<TrayProfile>,
    /// Id of the profile to check.
    pub active: Option<String>,
    /// Install items, shown right under the status line.
    pub installs: Vec<TrayInstall>,
    /// Show the "Don't ask again" item next to the install items.
    pub dont_ask: bool,
    /// The light of the keyboards is switched off: "Light on" has no check mark.
    pub light_off: bool,
}

/// A notification balloon. A click on it is [`TrayCommand::Install`] for `provider`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub provider: String,
    pub title: String,
    pub text: String,
}

/// What the menu is made of.
#[derive(Default)]
struct View {
    model: TrayModel,
    /// [`TrayConfig::tooltip`], empty before [`run`].
    tooltip: &'static str,
    autostart: Option<bool>,
}

/// Changes the tray from any thread. Clones share one tray.
#[derive(Clone, Default)]
pub struct TrayHandle {
    view: Arc<Mutex<View>>,
    tray: nuk_desktop::tray::TrayHandle,
}

impl TrayHandle {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the model. Before [`run`] starts it is simply the first thing shown.
    pub fn set(&self, model: TrayModel) {
        self.change(|view| view.model = model);
    }

    /// Shows a notification balloon. Before [`run`] starts it waits and shows when the loop runs.
    pub fn notify(&self, notice: Notice) {
        self.tray.notify(notice.provider, notice.title, notice.text);
    }

    /// Ends the message loop of [`run`], as "Quit" does, and closes an open menu.
    pub fn quit(&self) {
        self.tray.quit();
    }

    fn view(&self) -> MutexGuard<'_, View> {
        self.view.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes the view and shows it, under the lock so that two threads can not show theirs in the other order. A
    /// menu equal to the one on screen does nothing.
    fn change(&self, change: impl FnOnce(&mut View)) {
        let mut view = self.view();
        change(&mut view);
        self.tray
            .set(menu(&view.model, view.tooltip, view.autostart));
    }
}

/// The tooltip and the lines of the menu. `fallback` stands in for an empty status.
fn menu(model: &TrayModel, fallback: &str, autostart: Option<bool>) -> Shown {
    let status = if model.status.is_empty() {
        fallback
    } else {
        &model.status
    };
    let item = |id: String, text: &str, enabled| Entry::Command {
        id,
        text: text.into(),
        enabled,
    };
    let mut lines = vec![item(STATUS_ID.into(), status, false)];
    lines.extend(
        model
            .installs
            .iter()
            .map(|i| item(format!("{INSTALL_PREFIX}{}", i.provider), &i.label, true)),
    );
    if model.dont_ask {
        lines.push(item(DONT_ASK_ID.into(), "Don't ask again", true));
    }
    let profiles = model.profiles.iter().map(|p| Entry::Check {
        id: format!("{PROFILE_PREFIX}{}", p.id),
        text: p.name.clone(),
        checked: model.active.as_ref() == Some(&p.id),
        enabled: true,
    });
    lines.extend([
        Entry::Separator,
        Entry::Check {
            id: LIGHT_ID.into(),
            text: "Light on".into(),
            checked: !model.light_off,
            enabled: true,
        },
        Entry::Submenu {
            text: "Looks".into(),
            entries: profiles.collect(),
        },
        item(OPEN_ID.into(), "Open", true),
        Entry::Check {
            id: AUTOSTART_ID.into(),
            text: "Start with Windows".into(),
            checked: autostart.unwrap_or(false),
            enabled: autostart.is_some(),
        },
        Entry::Separator,
        item(QUIT_ID.into(), "Quit", true),
    ]);
    Shown {
        tooltip: status.into(),
        menu: lines,
    }
}

/// What the user asked for; `autostart` and `light_off` are what the check items show.
fn command(event: TrayEvent, autostart: Option<bool>, light_off: bool) -> Option<TrayCommand> {
    let id = match event {
        TrayEvent::Click => return Some(TrayCommand::Open),
        TrayEvent::NoticeClicked(provider) => return Some(TrayCommand::Install(provider)),
        TrayEvent::Chosen(id) => id,
        _ => return None,
    };
    Some(match id.as_str() {
        OPEN_ID => TrayCommand::Open,
        AUTOSTART_ID => TrayCommand::SetAutostart(!autostart.unwrap_or(false)),
        QUIT_ID => TrayCommand::Quit,
        DONT_ASK_ID => TrayCommand::DontAskInstall,
        LIGHT_ID => TrayCommand::SetLight(light_off),
        id => match id.strip_prefix(PROFILE_PREFIX) {
            Some(profile) => TrayCommand::SelectProfile(profile.into()),
            None => TrayCommand::Install(id.strip_prefix(INSTALL_PREFIX)?.into()),
        },
    })
}

fn handle_event(handle: &TrayHandle, on_command: &dyn Fn(TrayCommand) -> bool, event: TrayEvent) {
    let (autostart, light_off) = {
        let view = handle.view();
        (view.autostart, view.model.light_off)
    };
    let Some(command) = command(event, autostart, light_off) else {
        return;
    };
    let done = on_command(command.clone());
    match command {
        // The mark moves only when the change worked.
        TrayCommand::SetAutostart(on) if done => handle.change(|view| view.autostart = Some(on)),
        TrayCommand::Quit => handle.quit(),
        _ => {}
    }
}

/// Show the tray icon and run the message loop until "Quit" is chosen.
///
/// `on_command` runs on the calling thread. For `SetAutostart` it returns whether the change worked; on `false`
/// the check mark stays; that of the light follows the model. Errors: the tray icon can not be created, or the message
/// loop fails.
pub fn run(
    config: TrayConfig,
    handle: &TrayHandle,
    on_command: impl Fn(TrayCommand) -> bool + 'static,
) -> io::Result<()> {
    handle.change(|view| {
        view.tooltip = config.tooltip;
        view.autostart = config.autostart;
    });
    let on_event = {
        let handle = handle.clone();
        let on_command = Rc::new(on_command);
        move |event| handle_event(&handle, &*on_command, event)
    };
    let resource = IconImage::Resource(ICON_RESOURCE);
    let tray = Tray::new(&handle.tray, resource, on_event.clone()).or_else(|e| {
        log::warn!("cannot show the tray with its icon resource ({e}); using a plain icon");
        let plain = IconImage::Rgba {
            data: [0xff, 0xb5, 0x2e, 0xff].repeat(16 * 16),
            width: 16,
            height: 16,
        };
        Tray::new(&handle.tray, plain, on_event)
    })?;
    tray.run_loop()
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn full_model() -> TrayModel {
        TrayModel {
            status: "Board · Default".into(),
            profiles: vec![
                TrayProfile {
                    id: "a".into(),
                    name: "Default".into(),
                },
                TrayProfile {
                    id: "b".into(),
                    name: "Gaming".into(),
                },
            ],
            active: Some("b".into()),
            installs: vec![TrayInstall {
                provider: "wooting-rgb".into(),
                label: "Install Wooting support\u{2026}".into(),
            }],
            dont_ask: true,
            light_off: false,
        }
    }

    /// One line per entry: kind, id, text, then `on` and `off` for check mark and enabled.
    fn lines(entries: &[Entry]) -> Vec<String> {
        let off = |enabled: bool| if enabled { "" } else { " off" };
        let mut out = Vec::new();
        for entry in entries {
            match entry {
                Entry::Command { id, text, enabled } => {
                    out.push(format!("item {id} {text}{}", off(*enabled)));
                }
                Entry::Check {
                    id,
                    text,
                    checked,
                    enabled,
                } => out.push(format!(
                    "check {id} {text}{}{}",
                    if *checked { " on" } else { "" },
                    off(*enabled)
                )),
                Entry::Submenu { text, entries } => {
                    out.push(format!("sub {text}"));
                    out.extend(lines(entries).into_iter().map(|l| format!("> {l}")));
                }
                Entry::Separator => out.push("-".into()),
                other => panic!("an entry this menu has not: {other:?}"),
            }
        }
        out
    }

    #[test]
    fn the_menu_before_the_engine_says_anything() {
        let shown = menu(&TrayModel::default(), "Lampkey", Some(false));
        assert_eq!(shown.tooltip, "Lampkey");
        assert_eq!(
            lines(&shown.menu),
            [
                "item status Lampkey off",
                "-",
                "check light Light on on",
                // The kit greys a submenu without entries.
                "sub Looks",
                "item open Open",
                "check autostart Start with Windows",
                "-",
                "item quit Quit",
            ]
        );
    }

    #[test]
    fn the_menu_with_looks_a_missing_sdk_and_autostart_on() {
        let shown = menu(&full_model(), "Lampkey", Some(true));
        assert_eq!(shown.tooltip, "Board · Default");
        assert_eq!(
            lines(&shown.menu),
            [
                "item status Board · Default off",
                "item install:wooting-rgb Install Wooting support\u{2026}",
                "item dont-ask-install Don't ask again",
                "-",
                "check light Light on on",
                "sub Looks",
                "> check profile:a Default",
                "> check profile:b Gaming on",
                "item open Open",
                "check autostart Start with Windows on",
                "-",
                "item quit Quit",
            ]
        );
    }

    #[test]
    fn installs_without_dont_ask_the_light_off_and_no_autostart() {
        let model = TrayModel {
            installs: full_model().installs,
            light_off: true,
            ..TrayModel::default()
        };
        assert_eq!(
            lines(&menu(&model, "Lampkey", None).menu),
            [
                "item status Lampkey off",
                "item install:wooting-rgb Install Wooting support\u{2026}",
                "-",
                "check light Light on",
                "sub Looks",
                "item open Open",
                "check autostart Start with Windows off",
                "-",
                "item quit Quit",
            ]
        );
    }

    #[test]
    fn every_click_means_what_its_line_says() {
        let chosen = |id: &str| command(TrayEvent::Chosen(id.into()), Some(true), false);
        assert_eq!(
            command(TrayEvent::Click, None, false),
            Some(TrayCommand::Open)
        );
        assert_eq!(chosen("open"), Some(TrayCommand::Open));
        assert_eq!(chosen("quit"), Some(TrayCommand::Quit));
        assert_eq!(chosen("autostart"), Some(TrayCommand::SetAutostart(false)));
        assert_eq!(
            command(TrayEvent::Chosen("autostart".into()), Some(false), false),
            Some(TrayCommand::SetAutostart(true))
        );
        assert_eq!(chosen("light"), Some(TrayCommand::SetLight(false)));
        assert_eq!(
            command(TrayEvent::Chosen("light".into()), None, true),
            Some(TrayCommand::SetLight(true))
        );
        assert_eq!(
            chosen("dont-ask-install"),
            Some(TrayCommand::DontAskInstall)
        );
        assert_eq!(
            chosen("profile:b"),
            Some(TrayCommand::SelectProfile("b".into()))
        );
        let install = Some(TrayCommand::Install("wooting-rgb".into()));
        assert_eq!(chosen("install:wooting-rgb"), install);
        assert_eq!(
            command(TrayEvent::NoticeClicked("wooting-rgb".into()), None, false),
            install
        );
        assert_eq!(chosen("status"), None);
    }

    #[test]
    fn the_autostart_mark_moves_only_when_the_change_worked() {
        let handle = TrayHandle::new();
        handle.change(|view| view.autostart = Some(false));
        let asked = RefCell::new(Vec::new());
        let click = |works: bool| {
            let answer = |command: TrayCommand| {
                asked.borrow_mut().push(command);
                works
            };
            handle_event(&handle, &answer, TrayEvent::Chosen("autostart".into()));
        };

        click(false);
        assert_eq!(handle.view().autostart, Some(false));
        click(true);
        assert_eq!(handle.view().autostart, Some(true));
        assert_eq!(
            *asked.borrow(),
            [
                TrayCommand::SetAutostart(true),
                TrayCommand::SetAutostart(true)
            ]
        );
    }

    #[test]
    fn setting_an_equal_model_changes_nothing() {
        let handle = TrayHandle::new();
        let model = full_model();
        handle.set(model.clone());
        handle.set(model.clone());
        assert_eq!(handle.view().model, model);
    }

    /// The test binary has no icon resource, so this also takes the plain icon.
    #[test]
    #[cfg(windows)]
    #[ignore = "puts an icon in the notification area for a moment; run with --ignored"]
    fn the_tray_starts_and_quit_ends_its_loop() {
        let handle = TrayHandle::new();
        handle.set(full_model());
        // Before the loop, so it returns at once.
        handle.quit();
        let config = TrayConfig {
            tooltip: "Lampkey test",
            autostart: Some(false),
        };
        run(config, &handle, |_| true).unwrap();
    }
}
