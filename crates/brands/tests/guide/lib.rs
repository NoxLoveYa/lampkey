//! Acme keyboards, written to over HID. Made up: the sample of docs/ADDING-A-BRAND.md.

#![forbid(unsafe_code)]

mod packet;
#[cfg(test)]
mod tests;

use std::io;

use led_core::{
    AnswerBy, AppId, Greeting, HidBoard, HidBrand, HidBus, HidLink, HidPort, HidProvider, Layout,
    LayoutStatus, LightHid, Model, Provider, ProviderError, Rgb, SendBy, VendorHid,
    provider::{LibraryRef, ProviderFactory, UsbMatch},
};

/// Vendor and product id of the P6 on its cable.
const P6: (u16, u16) = (0x1234, 0x0006);
/// What the board calls its model, and the only firmware of it that was tried.
const MODEL: u8 = 6;
const FIRMWARE: u8 = 3;
/// The effect a P6 comes with.
const DEFAULT: u8 = 1;

struct Acme;

impl HidBrand for Acme {
    /// The effect the board has saved: its own light.
    type Board = u8;

    fn hid(&self) -> LightHid {
        LightHid {
            hid: VendorHid {
                usage_page: 0xFF60,
                usage: 0x61,
                input_report: 33,
                feature_report: 33,
                boards: &[AppId { usb: P6, model: P6 }],
            },
            send: SendBy::Feature,
            answer: AnswerBy::Input,
        }
    }

    /// Only asks: this port cannot send light.
    fn greet(&self, _: &HidBoard, port: &mut dyn HidPort) -> io::Result<Greeting<u8>> {
        let info = port.ask(&packet::info(), &|a| a[1] == packet::INFO)?;
        if (info[2], info[3]) != (MODEL, FIRMWARE) {
            return Ok(Greeting::Refused(
                "Lampkey doesn't know this keyboard's firmware".into(),
            ));
        }
        let effect = port.ask(&packet::read_effect(), &|a| a[1] == packet::READ_EFFECT)?[2];
        let mut model = Model {
            slug: "p6",
            name: "Acme P6",
            layout: "acme/p6-ansi",
            status: LayoutStatus::Exact,
            matrix: (packet::ROWS, packet::COLUMNS),
            max_fps: 30,
            board: effect,
        };
        if effect != packet::LIVE {
            return Ok(Greeting::Known(model));
        }
        // Ours, which the board saved: a crash, a power cut or an unplug left it.
        model.board = DEFAULT;
        Ok(Greeting::InOurMode {
            model,
            // It was read before in this run: that effect, not the default.
            own_light_from: |effect, before| *effect = before,
        })
    }

    /// The effect that shows our colours. The board saves it, so it is never sent with a frame.
    fn start(&self, _: &mut u8, link: &mut dyn HidLink) -> io::Result<()> {
        link.send(&packet::set_effect(packet::LIVE))
    }

    fn show(
        &self,
        _: &mut u8,
        link: &mut dyn HidLink,
        layout: &Layout,
        frame: &[Rgb],
    ) -> io::Result<()> {
        let rows = packet::rows(layout, frame);
        rows.iter().try_for_each(|report| link.send(report))
    }

    fn restore(&self, effect: &mut u8, link: &mut dyn HidLink) -> io::Result<()> {
        link.send(&packet::set_effect(*effect))
    }
}

struct Factory;

/// What `crates/brands` registers.
pub const fn factory() -> &'static dyn ProviderFactory {
    &Factory
}

impl ProviderFactory for Factory {
    fn id(&self) -> &'static str {
        "acme-hid"
    }

    fn name(&self) -> &'static str {
        "Acme"
    }

    fn matrix_size(&self, model: &str) -> Option<(u8, u8)> {
        (model == "Acme P6").then_some((packet::ROWS, packet::COLUMNS))
    }

    fn usb_matches(&self) -> &'static [UsbMatch] {
        &[UsbMatch {
            vid: P6.0,
            pid: P6.1,
            pid_mask: 0xFFFF,
        }]
    }

    fn load(
        &self,
        _: Option<&LibraryRef>,
        hid: &'static dyn HidBus,
    ) -> Result<Box<dyn Provider>, ProviderError> {
        // "acme" begins the device ids, "Acme" names a board that is left alone.
        Ok(Box::new(HidProvider::new("acme", "Acme", Acme, hid)))
    }
}
