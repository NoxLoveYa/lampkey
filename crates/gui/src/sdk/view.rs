//! What the SDK dialog and the SDK list of the Devices screen say, as plain data the controller copies into Slint.
//! Copy follows `docs/UX.md`: titles are questions, one plain sentence of consequence, buttons name the action.

use std::path::Path;

use led_core::device::SdkOffer;

use super::{
    library::Library,
    machine::{Flow, Machine, RemoveStage},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    None,
    Consent,
    Working,
    Failed,
    ConfirmRemove,
}

/// One line of the consent dialog; `link` makes a link button after the value.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fact {
    pub label: String,
    pub value: String,
    pub link_text: String,
    pub link_url: String,
    pub mono: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Dialog {
    pub phase: Phase,
    pub title: String,
    pub body: String,
    /// A muted line under the facts.
    pub note: String,
    pub facts: Vec<Fact>,
    pub primary: String,
    /// The primary button is red (Remove).
    pub danger: bool,
    /// 0..1 while a bar shows, negative for none.
    pub progress: f32,
    pub stage: String,
    pub can_cancel: bool,
    /// The error in plain words (`Phase::Failed`).
    pub error: String,
    pub cancel_text: String,
}

/// "176 KB", "1.4 MB": what the catalog's byte count looks like to a person.
pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB * KB {
        format!("{} KB", (b / KB).round().max(1.0))
    } else {
        format!("{:.1} MB", b / (KB * KB))
    }
}

fn link(label: &str, text: &str, url: &str) -> Fact {
    Fact {
        label: label.into(),
        link_text: text.into(),
        link_url: url.into(),
        ..Fact::default()
    }
}

fn consent(
    offer: &SdkOffer,
    from: Option<&str>,
    note: Option<&str>,
    library: &Library,
    providers_dir: &Path,
) -> Dialog {
    let (title, body, primary) = match from {
        Some(have) => (
            format!("Update {}?", offer.name),
            format!(
                "Version {have} is installed. {} is the newest. The old version stays until the new one works.",
                offer.version
            ),
            "Update",
        ),
        None => (
            format!("Install {} support?", offer.vendor),
            format!(
                "led-setter needs {}'s lighting SDK to control your keyboard. It isn't part of the app, so it is downloaded once.",
                offer.vendor
            ),
            "Install",
        ),
    };
    let source = library
        .catalog
        .provider(&offer.provider)
        .map(|p| p.source_url.clone())
        .unwrap_or_default();
    let mut facts = vec![
        Fact {
            label: "SDK".into(),
            value: format!("{} {}", offer.name, offer.version),
            ..Fact::default()
        },
        Fact {
            label: "Download".into(),
            value: format!("{} from {}", size_text(offer.size), offer.download_host),
            ..Fact::default()
        },
        Fact {
            label: "Licence".into(),
            value: offer.license.clone(),
            link_text: "Read licence".into(),
            link_url: offer.license_url.clone(),
            ..Fact::default()
        },
        link("Source code", "View source", &source),
        Fact {
            label: "Installs to".into(),
            value: providers_dir
                .join(&offer.provider)
                .join(&offer.version)
                .display()
                .to_string(),
            mono: true,
            ..Fact::default()
        },
    ];
    if let Some(requires) = &offer.requires {
        facts.insert(
            2,
            Fact {
                label: "Needs".into(),
                value: format!("{requires} running"),
                ..Fact::default()
            },
        );
    }
    Dialog {
        phase: Phase::Consent,
        title,
        body,
        note: note
            .unwrap_or("Nothing is downloaded until you choose the button.")
            .into(),
        facts,
        primary: primary.into(),
        progress: -1.0,
        can_cancel: true,
        cancel_text: "Cancel".into(),
        ..Dialog::default()
    }
}

fn working(title: String, stage: String, progress: f32, can_cancel: bool) -> Dialog {
    Dialog {
        phase: Phase::Working,
        title,
        stage,
        progress,
        can_cancel,
        cancel_text: "Cancel".into(),
        ..Dialog::default()
    }
}

/// The dialog for the machine's flow; `Phase::None` hides it.
pub fn dialog(machine: &Machine, library: &Library, providers_dir: &Path) -> Dialog {
    match machine.flow() {
        Flow::Idle => Dialog::default(),
        Flow::Consent { offer, from, note } => consent(
            offer,
            from.as_deref(),
            note.as_deref(),
            library,
            providers_dir,
        ),
        Flow::Downloading {
            offer, done, total, ..
        } => {
            let fraction = if *total == 0 {
                0.0
            } else {
                (*done as f64 / *total as f64).min(1.0) as f32
            };
            let stage = if done < total {
                format!(
                    "Downloading… {} of {}",
                    size_text(*done),
                    size_text(*total)
                )
            } else {
                "Checking the download…".into()
            };
            working(
                format!("Installing {}", offer.name),
                stage,
                fraction,
                true,
            )
        }
        Flow::Loading { offer, .. } => working(
            format!("Installing {}", offer.name),
            "Loading the SDK…".into(),
            1.0,
            false,
        ),
        Flow::Finishing { offer, .. } => working(
            format!("Installing {}", offer.name),
            "Finishing up…".into(),
            1.0,
            false,
        ),
        Flow::Failed { title, message, .. } => Dialog {
            phase: Phase::Failed,
            title: title.clone(),
            error: message.clone(),
            primary: "Retry".into(),
            progress: -1.0,
            can_cancel: true,
            cancel_text: "Close".into(),
            ..Dialog::default()
        },
        Flow::ConfirmRemove { name, .. } => Dialog {
            phase: Phase::ConfirmRemove,
            title: format!("Remove {name}?"),
            body: "The keyboards that need it stop being lit by led-setter until you install it again. Their colors stay saved.".into(),
            primary: "Remove SDK".into(),
            danger: true,
            progress: -1.0,
            can_cancel: true,
            cancel_text: "Cancel".into(),
            ..Dialog::default()
        },
        Flow::Removing { name, stage, .. } => working(
            format!("Removing {name}"),
            match stage {
                RemoveStage::Unloading => "Turning the SDK off…".into(),
                RemoveStage::Deleting => "Deleting its files…".into(),
            },
            -1.0,
            false,
        ),
    }
}

/// The line of the update banner: empty when no installed SDK has a newer build, or while a dialog is on.
pub fn update_banner(library: &Library, machine: &Machine) -> String {
    if !machine.is_idle() {
        return String::new();
    }
    match library.updates().as_slice() {
        [] => String::new(),
        [one] => format!(
            "{} {} is available. You have {}.",
            one.name, one.to, one.from
        ),
        many => format!("Updates are available for {} lighting SDKs.", many.len()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    Installed,
    Update,
    Installing,
    Error,
}

/// One provider of the "Lighting SDKs" list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    /// "Wooting · MPL-2.0 · 176 KB"
    pub meta: String,
    pub status: Status,
    /// The chip: "Not installed", "Installing 45 %", "Installed v1.8.0", "Update available v1.9.0", "Error".
    pub chip: String,
    /// A line under the meta: the error, or what an update brings.
    pub note: String,
    /// 0..1 while installing, else negative.
    pub progress: f32,
    pub can_install: bool,
    pub can_update: bool,
    pub can_remove: bool,
}

pub fn rows(library: &Library, machine: &Machine) -> Vec<Row> {
    let busy = !machine.is_idle();
    library
        .listed()
        .map(|(provider, offer)| {
            let installed = library.installed.get(&provider.id);
            let update = library.update_for(&provider.id);
            let working = machine.provider() == Some(provider.id.as_str())
                && matches!(
                    machine.flow(),
                    Flow::Downloading { .. }
                        | Flow::Loading { .. }
                        | Flow::Finishing { .. }
                        | Flow::Removing { .. }
                );
            let error = machine.error_of(&provider.id);
            let (status, chip, progress) = match (working, error, installed, &update) {
                (true, _, _, _) => match machine.flow() {
                    Flow::Downloading { done, total, .. } => {
                        let pct = if *total == 0 {
                            0
                        } else {
                            (done * 100 / total).min(100)
                        };
                        (
                            Status::Installing,
                            format!("Installing {pct} %"),
                            pct as f32 / 100.0,
                        )
                    }
                    Flow::Removing { .. } => (Status::Installing, "Removing".into(), -1.0),
                    _ => (Status::Installing, "Installing".into(), 1.0),
                },
                (false, Some(_), _, _) => (Status::Error, "Error".into(), -1.0),
                (false, None, Some(_), Some(up)) => {
                    (Status::Update, format!("Update available v{}", up.to), -1.0)
                }
                (false, None, Some(have), None) => {
                    (Status::Installed, format!("Installed v{have}"), -1.0)
                }
                (false, None, None, _) => (Status::NotInstalled, "Not installed".into(), -1.0),
            };
            let note = match (error, &update) {
                (Some(why), _) => why.to_owned(),
                (None, Some(up)) => format!("Version {} is installed.", up.from),
                (None, None) => String::new(),
            };
            let free = !busy;
            Row {
                id: provider.id.clone(),
                name: provider.name.clone(),
                meta: format!(
                    "{} · {} · {}",
                    provider.vendor,
                    provider.license,
                    size_text(offer.size)
                ),
                status,
                chip,
                note,
                progress,
                can_install: free && installed.is_none(),
                can_update: free && update.is_some(),
                can_remove: free && installed.is_some(),
            }
        })
        .collect()
}
