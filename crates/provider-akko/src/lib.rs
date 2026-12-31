//! Akko keyboards, written to over HID with no vendor library. What every model is asked, and how its own lighting is
//! read and given back, is here and in [`talk`] and [`packet`]. A model is a module of its own with a line in `MODELS`:
//! it says what tells it apart and how it shows a frame. What is known of the protocol, and from where, is in the crate
//! README.

#![forbid(unsafe_code)]
// A crate with no tried board has no model at all without `untested-boards`.
#![cfg_attr(not(any(test, feature = "untested-boards")), allow(dead_code))]

#[cfg(any(test, feature = "untested-boards"))]
mod he5075;
mod packet;
mod talk;
#[cfg(test)]
mod tests;

use std::{collections::BTreeSet, io, sync::LazyLock, thread};

use led_core::{
    AnswerBy, AppId, Greeting, HidBoard, HidBrand, HidBus, HidLink, HidPort, HidProvider, Layout,
    LayoutStatus, LightHid, Model, Provider, ProviderError, Rgb, SendBy, VendorHid,
    provider::{LibraryRef, ProviderFactory, UsbMatch},
};

use packet::{Lighting, REPORT_LEN};

/// The vendor id of the chip maker (ROYUAN), which many brands share.
const VID: u16 = 0x3151;

/// The models this build drives. One that nobody has tried on real hardware is here only with `untested-boards`, and its
/// layout files are in `layouts-untested/`.
const MODELS: &[&AkkoModel] = &[
    #[cfg(any(test, feature = "untested-boards"))]
    &he5075::MODEL,
];

/// What sets a model apart.
struct AkkoModel {
    /// What it answers to the identify command.
    device_ids: &'static [u32],
    /// Its product ids on a cable, never its bootloader's.
    pids: &'static [u16],
    /// The model in device ids.
    slug: &'static str,
    name: &'static str,
    layout: &'static str,
    matrix: (u8, u8),
    max_fps: u16,
    /// The lighting that shows the frames. The board saves it.
    live: Lighting,
    /// What a board gets back that was found in `live` and not read before by this process: its own lighting is lost.
    default: Lighting,
    frames: fn() -> Box<dyn Frames>,
}

/// How a model puts frames on its board, with what it remembers of what it sent. A new one is made in `start`, so that
/// nothing sent earlier is taken to be on the board still.
trait Frames: Send {
    fn show(&mut self, link: &mut dyn HidLink, layout: &Layout, frame: &[Rgb]) -> io::Result<()>;
}

/// What is kept of one board.
struct Board {
    model: &'static AkkoModel,
    /// Its own lighting.
    own: Lighting,
    frames: Box<dyn Frames>,
}

fn usb_ids() -> BTreeSet<(u16, u16)> {
    let pids = MODELS.iter().flat_map(|model| model.pids);
    pids.map(|&pid| (VID, pid)).collect()
}

static APP_IDS: LazyLock<Vec<AppId>> = LazyLock::new(|| {
    let ids = usb_ids().into_iter();
    ids.map(|usb| AppId { usb, model: usb }).collect()
});

static USB_MATCHES: LazyLock<Vec<UsbMatch>> = LazyLock::new(|| {
    let exact = |(vid, pid)| UsbMatch {
        vid,
        pid,
        pid_mask: 0xFFFF,
    };
    usb_ids().into_iter().map(exact).collect()
});

struct Akko;

impl HidBrand for Akko {
    type Board = Board;

    fn hid(&self) -> LightHid {
        LightHid {
            hid: VendorHid {
                usage_page: 0xFFFF,
                usage: 0x02,
                input_report: 0,
                feature_report: REPORT_LEN as u16,
                boards: &APP_IDS,
            },
            send: SendBy::Feature,
            // The first look at an answer is this long after its question, which also keeps the questions apart.
            answer: AnswerBy::Feature { after: talk::GAP },
        }
    }

    fn greet(&self, _: &HidBoard, port: &mut dyn HidPort) -> io::Result<Greeting<Board>> {
        let (device, firmware) = talk::identify(port)?;
        let Some(&model) = MODELS.iter().find(|m| m.device_ids.contains(&device)) else {
            log::info!("Akko: no model has the device id {device}");
            let why = "Lampkey doesn't know this keyboard's model";
            return Ok(Greeting::Refused(why.into()));
        };
        let Some(mut own) = Lighting::parse(&talk::lighting(port)?) else {
            let why = "Lampkey can't read this keyboard's lighting";
            return Ok(Greeting::Refused(why.into()));
        };
        log::info!(
            "{}: device id {device}, firmware {firmware:x}, lighting: {own}",
            model.name
        );
        // Ours, which the board saved: a crash, a power cut or an unplug while it was lit left it there.
        let in_our_mode = own.mode() == model.live.mode();
        if in_our_mode {
            own = model.default;
        }
        let known = Model {
            slug: model.slug,
            name: model.name,
            layout: model.layout,
            // The board says its model, not whether it is ANSI or ISO.
            status: LayoutStatus::Guessed,
            matrix: model.matrix,
            max_fps: model.max_fps,
            board: Board {
                model,
                own,
                frames: (model.frames)(),
            },
        };
        Ok(if in_our_mode {
            Greeting::InOurMode {
                model: known,
                own_light_from: |now, before| now.own = before.own,
            }
        } else {
            Greeting::Known(known)
        })
    }

    fn start(&self, board: &mut Board, link: &mut dyn HidLink) -> io::Result<()> {
        // A new link, a restore or a system sleep: the board may have lost what it was sent.
        board.frames = (board.model.frames)();
        // The board saves the mode, so it is not set when the board is in it.
        let now = Lighting::parse(&talk::lighting(link)?);
        if now.is_none_or(|now| now.mode() != board.model.live.mode()) {
            talk::set_lighting(link, &board.model.live)?;
        }
        Ok(())
    }

    fn show(
        &self,
        board: &mut Board,
        link: &mut dyn HidLink,
        layout: &Layout,
        frame: &[Rgb],
    ) -> io::Result<()> {
        board.frames.show(link, layout, frame)
    }

    fn restore(&self, board: &mut Board, link: &mut dyn HidLink) -> io::Result<()> {
        // A frame may have gone just before.
        thread::sleep(talk::GAP);
        talk::set_lighting(link, &board.own)
    }
}

struct Factory;

/// What `crates/brands` registers.
pub const fn factory() -> &'static dyn ProviderFactory {
    &Factory
}

impl ProviderFactory for Factory {
    fn id(&self) -> &'static str {
        "akko-hid"
    }

    fn name(&self) -> &'static str {
        "Akko"
    }

    fn matrix_size(&self, model: &str) -> Option<(u8, u8)> {
        MODELS.iter().find(|m| m.name == model).map(|m| m.matrix)
    }

    fn usb_matches(&self) -> &'static [UsbMatch] {
        &USB_MATCHES
    }

    fn load(
        &self,
        _: Option<&LibraryRef>,
        hid: &'static dyn HidBus,
    ) -> Result<Box<dyn Provider>, ProviderError> {
        Ok(Box::new(HidProvider::new("akko", "Akko", Akko, hid)))
    }
}
