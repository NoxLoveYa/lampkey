//! The 5075 V3 HE (75 % ANSI with a knob, Hall effect). The whole board shows one colour: there is no live way to light
//! single keys. Its layout's matrix cells are row and place in the row, and no cell is ever sent to it.

mod colour;

use std::{io, thread, time::Instant};

use led_core::{HidLink, Layout, Rgb};

use crate::{
    AkkoModel, Frames,
    packet::{Report, he5075},
    talk::GAP,
};

pub(crate) const MODEL: AkkoModel = AkkoModel {
    device_ids: &[3357, 2807],
    // Other models have these ids too, so the device id decides. Never the bootloader's (502A).
    pids: &[0x5030, 0x502F],
    slug: "5075v3he",
    name: "Akko 5075 V3 HE",
    layout: "akko/5075-v3-he-ansi",
    matrix: (6, 15),
    max_fps: 30,
    live: he5075::LIVE,
    default: he5075::DEFAULT,
    frames: || Box::<OneColour>::default(),
};

/// The colour last sent, and when.
#[derive(Default)]
struct OneColour(Option<(Rgb, Instant)>);

impl Frames for OneColour {
    fn show(&mut self, link: &mut dyn HidLink, layout: &Layout, frame: &[Rgb]) -> io::Result<()> {
        let colour = colour::one_colour(layout, frame);
        if let Some((shown, at)) = self.0 {
            if shown == colour {
                return Ok(());
            }
            if let Some(wait) = GAP.checked_sub(at.elapsed()) {
                thread::sleep(wait);
            }
        }
        link.send(Report::colour(colour).bytes())?;
        self.0 = Some((colour, Instant::now()));
        Ok(())
    }
}
