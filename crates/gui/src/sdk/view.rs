//! What the driver dialog and the driver line of the keyboard setup say, as plain data the controller copies into
//! Slint. Titles are questions, one plain sentence of consequence, buttons name the action. On screen the vendor's SDK
//! is "the driver".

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
            format!("Update the {} driver?", offer.vendor),
            format!("You have {have}. The old version stays until the new one works."),
            "Update",
        ),
        None => (
            format!("Install the {} driver?", offer.vendor),
            format!(
                "led-setter needs {}'s own lighting driver to reach your keyboard. It is not part of the app, so it is downloaded once.",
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
            label: "Driver".into(),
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
            link_text: "Read it".into(),
            link_url: offer.license_url.clone(),
            ..Fact::default()
        },
        link("Source code", "View it", &source),
        Fact {
            label: "Goes to".into(),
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
        note: note.map_or_else(
            || format!("Nothing is downloaded until you choose {primary}."),
            str::to_owned,
        ),
        facts,
        primary: primary.into(),
        progress: -1.0,
        can_cancel: true,
        cancel_text: "Not now".into(),
        ..Dialog::default()
    }
}

fn installing(from: Option<&String>) -> &'static str {
    match from {
        Some(_) => "Updating the driver",
        None => "Installing the driver",
    }
}

fn working(title: &str, stage: String, progress: f32, can_cancel: bool) -> Dialog {
    Dialog {
        phase: Phase::Working,
        title: title.into(),
        stage,
        progress,
        can_cancel,
        cancel_text: "Stop".into(),
        ..Dialog::default()
    }
}

fn vendor(library: &Library, provider: &str) -> String {
    library
        .catalog
        .provider(provider)
        .map_or_else(|| provider.to_owned(), |p| p.vendor.clone())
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
            from, done, total, ..
        } => {
            let fraction = if *total == 0 {
                0.0
            } else {
                (*done as f64 / *total as f64).min(1.0) as f32
            };
            let stage = if done < total {
                format!("Downloading, {} of {}", size_text(*done), size_text(*total))
            } else {
                "Checking the download".into()
            };
            working(installing(from.as_ref()), stage, fraction, true)
        }
        Flow::Loading { from, .. } => working(
            installing(from.as_ref()),
            "Starting the driver".into(),
            1.0,
            false,
        ),
        Flow::Finishing { from, .. } => {
            working(installing(from.as_ref()), "Finishing up".into(), 1.0, false)
        }
        Flow::Failed { title, message, .. } => Dialog {
            phase: Phase::Failed,
            title: title.clone(),
            error: message.clone(),
            primary: "Try again".into(),
            progress: -1.0,
            can_cancel: true,
            cancel_text: "Close".into(),
            ..Dialog::default()
        },
        Flow::ConfirmRemove { provider, .. } => Dialog {
            phase: Phase::ConfirmRemove,
            title: format!("Remove the {} driver?", vendor(library, provider)),
            body: format!(
                "led-setter cannot light your {} keyboards until you install it again. Your looks stay.",
                vendor(library, provider)
            ),
            primary: "Remove".into(),
            progress: -1.0,
            can_cancel: true,
            cancel_text: "Cancel".into(),
            ..Dialog::default()
        },
        Flow::Removing { stage, .. } => working(
            "Removing the driver",
            match stage {
                RemoveStage::Unloading => "Turning the driver off".into(),
                RemoveStage::Deleting => "Deleting its files".into(),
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
        [one] => format!("{} {} is ready. You have {}.", one.name, one.to, one.from),
        many => format!("Updates are ready for {} drivers.", many.len()),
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

/// The driver of one vendor, as the setup of a keyboard shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub status: Status,
    /// "Not installed", "Installing, 45%", "1.8.0, up to date", "1.9.0 is ready, you have 1.8.0".
    pub line: String,
    pub can_install: bool,
    pub can_update: bool,
    pub can_remove: bool,
}

pub fn rows(library: &Library, machine: &Machine) -> Vec<Row> {
    // Only a job takes the buttons away, not a question: the focus goes back to the button that asked it.
    let busy = matches!(
        machine.flow(),
        Flow::Downloading { .. }
            | Flow::Loading { .. }
            | Flow::Finishing { .. }
            | Flow::Removing { .. }
    );
    library
        .listed()
        .map(|(provider, _)| {
            let installed = library.installed.get(&provider.id);
            let update = library.update_for(&provider.id);
            let working = busy && machine.provider() == Some(provider.id.as_str());
            let error = machine.error_of(&provider.id);
            let (status, line) = match (working, error, installed, &update) {
                (true, _, _, _) => match machine.flow() {
                    Flow::Downloading { done, total, .. } => {
                        let pct = if *total == 0 {
                            0
                        } else {
                            (done * 100 / total).min(100)
                        };
                        (Status::Installing, format!("Installing, {pct}%"))
                    }
                    Flow::Removing { .. } => (Status::Installing, "Removing".into()),
                    _ => (Status::Installing, "Installing".into()),
                },
                // A failed update leaves the old version working: the row stays as it was and says so.
                (false, Some(_), Some(have), up) if machine.update_failed(&provider.id) => (
                    if up.is_some() {
                        Status::Update
                    } else {
                        Status::Installed
                    },
                    format!("Update failed, you have {have}"),
                ),
                (false, Some(_), _, _) => (Status::Error, "The last try failed".into()),
                (false, None, Some(_), Some(up)) => (
                    Status::Update,
                    format!("{} is ready, you have {}", up.to, up.from),
                ),
                (false, None, Some(have), None) => {
                    (Status::Installed, format!("{have}, up to date"))
                }
                (false, None, None, _) => (Status::NotInstalled, "Not installed".into()),
            };
            Row {
                id: provider.id.clone(),
                name: provider.name.clone(),
                status,
                line,
                can_install: !busy && installed.is_none(),
                can_update: !busy && update.is_some(),
                can_remove: !busy && installed.is_some(),
            }
        })
        .collect()
}
