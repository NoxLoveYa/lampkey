//! The [`Provider`] of a brand without a vendor library. The brand says which boards it drives, how one is asked what
//! it is and what its packets are ([`HidBrand`]). [`HidProvider`] does the rest, and keeps these for every brand:
//!
//! 1. A board is only asked until [`HidBrand::greet`] has said that it is known. One it does not know is listed as
//!    refused, with why, is never sent light and is asked again only after it was plugged in again.
//! 2. A frame goes to the brand only with one colour for each key of its layout.
//! 3. A board is `<brand>:<slug>:<n>`, the same while it stays plugged in, and after a replug as far as the bus knows it
//!    again. Two of one model have two. One the bus leaves out although it is still there, as another of its USB id
//!    arrives, is not unplugged.
//! 4. After any failed turn the board is closed: `Disconnected`, until it is opened and greeted anew. The bus opens one
//!    that missed a deadline only after a replug.
//! 5. A board that was sent light gets its own back on restore, on quit and when the provider is dropped, and no other
//!    board is written then. What `greet` read is kept for as long as the board stays plugged in, also over a failure,
//!    so that our own colours are never taken for its light.
//!
//! `led_core::testing::hid_rules` checks a brand's code against them.

use std::io;

use crate::{
    color::Rgb,
    hid::{HidBoard, HidBus, HidLight, HidLink, HidPort, LightHid},
    layout::Layout,
    provider::{
        Capabilities, DeviceId, DeviceInfo, LayoutStatus, Lighting, Provider, ProviderError,
        RefusedBoard,
    },
};

#[cfg(test)]
mod tests;

/// What a brand without a vendor library writes: its ids, its packets and its layouts.
pub trait HidBrand: Send + 'static {
    /// What [`Self::greet`] read of a board and the other two need: above all the board's own light. Nothing about the
    /// link belongs here, such as whether a mode was switched on over it: after a failed turn of a board that was sent
    /// light, what was read before is kept for the next link.
    type Board: Send + 'static;

    /// The boards this brand drives, each under its exact USB id, and the interface that takes their light.
    fn hid(&self) -> LightHid;

    /// Asks a board what it is. Every question must leave the board as it is: a question is a report too, and the
    /// board is not known yet. What `restore` needs must be what the board has saved, where it can tell that apart
    /// from what it shows: after a crash, or a quit that left the light on, it still shows ours.
    fn greet(&self, board: &HidBoard, port: &mut dyn HidPort) -> io::Result<Greeting<Self::Board>>;

    /// Shows one frame: one colour for each key of `layout`, in its order. All of it is one turn, with one limit of
    /// time.
    fn show(
        &self,
        board: &mut Self::Board,
        link: &mut dyn HidLink,
        layout: &Layout,
        frame: &[Rgb],
    ) -> io::Result<()>;

    /// Puts the board's own light back, as `greet` read it.
    fn restore(&self, board: &mut Self::Board, link: &mut dyn HidLink) -> io::Result<()>;
}

/// What a board turned out to be.
pub enum Greeting<B> {
    /// A model and a firmware that the brand knows: it may be sent light.
    Known(Model<B>),
    /// Anything else, with what Lampkey does not know. The window shows it and ends it with ", so it leaves it
    /// alone.": "Lampkey doesn't know this keyboard's firmware".
    Refused(String),
}

pub struct Model<B> {
    /// The model in device ids: `a75`.
    pub slug: &'static str,
    /// The model as a person says it, as its layout files give it: `Acme A75`.
    pub name: &'static str,
    /// The id of the detected layout: `acme/a75-ansi`.
    pub layout: &'static str,
    /// How sure that is: `Exact` when the board said it, else `Guessed`.
    pub status: LayoutStatus,
    /// `(rows, columns)` of the light matrix: the plain grid the board gets when no file has `layout`.
    pub matrix: (u8, u8),
    /// Frames per second that the board keeps up with.
    pub max_fps: u16,
    pub board: B,
}

/// A board that was seen, and what is remembered of it.
struct Seat<B> {
    at: HidBoard,
    /// The `n` of its id.
    number: u32,
    there: bool,
    /// Set while it is open and known.
    light: Option<HidLight>,
    /// What the greeting said.
    model: Option<Model<B>>,
    refused: Option<String>,
    /// It was sent light and has not got its own back.
    changed: bool,
}

impl<B> Seat<B> {
    fn new(at: HidBoard) -> Self {
        Self {
            at,
            number: 0,
            there: true,
            light: None,
            model: None,
            refused: None,
            changed: false,
        }
    }

    /// Plugged in again: nothing of before holds but the number.
    fn start_over(&mut self, at: HidBoard) {
        let number = self.number;
        *self = Self {
            number,
            ..Self::new(at)
        };
    }

    /// Its interface is gone. Where the system does not say when a board arrived, that is the one sign of a replug;
    /// else it may come back without ever having left.
    fn gone(&mut self) {
        if self.at.arrived == 0 {
            self.start_over(self.at.clone());
        }
        self.there = false;
        self.light = None;
    }

    fn greeted(&self) -> bool {
        self.model.is_some() || self.refused.is_some()
    }

    fn slug(&self) -> &'static str {
        match &self.model {
            Some(model) if self.refused.is_none() => model.slug,
            _ => "unknown",
        }
    }

    fn id(&self, brand: &str) -> DeviceId {
        DeviceId(format!("{brand}:{}:{}", self.slug(), self.number))
    }

    /// One turn of writes to an open board. A failed one closes it.
    fn write(
        &mut self,
        send: impl FnOnce(&mut B, &mut dyn HidLink) -> io::Result<()>,
    ) -> Result<(), ProviderError> {
        let (Some(light), Some(model)) = (&mut self.light, &mut self.model) else {
            return Err(ProviderError::Disconnected);
        };
        // Said before it is tried: a turn that fails part way may have changed the board.
        self.changed = true;
        let written = light.frame(|link| send(&mut model.board, link));
        written.map_err(|e| {
            log::warn!("{}: a write to the keyboard failed: {e}", model.name);
            self.light = None;
            ProviderError::Disconnected
        })
    }
}

/// The board that `dev` names, among those that are there.
fn find<'a, B>(
    seats: &'a mut [Seat<B>],
    brand: &str,
    dev: &DeviceId,
) -> Result<&'a mut Seat<B>, ProviderError> {
    let mut gone = false;
    for seat in seats {
        if seat.id(brand) == *dev {
            if seat.there {
                return Ok(seat);
            }
            gone = true;
        }
    }
    Err(if gone {
        ProviderError::Disconnected
    } else {
        ProviderError::UnknownDevice(dev.clone())
    })
}

pub struct HidProvider<H: HidBrand> {
    /// The brand in device ids: `acme`.
    id: &'static str,
    /// The brand as a person says it: `Acme`.
    name: &'static str,
    brand: H,
    bus: &'static dyn HidBus,
    seats: Vec<Seat<H::Board>>,
}

impl<H: HidBrand> HidProvider<H> {
    /// `id` begins the device ids (`acme`), `name` names a board that is not known (`Acme`). Opens nothing yet.
    pub fn new(id: &'static str, name: &'static str, brand: H, bus: &'static dyn HidBus) -> Self {
        Self {
            id,
            name,
            brand,
            bus,
            seats: Vec::new(),
        }
    }

    /// Sees which boards are there, and greets those that are not open.
    fn look(&mut self) {
        let hid = self.brand.hid();
        let found = match self.bus.boards(&hid) {
            Ok(found) => found,
            Err(e) => {
                log::warn!("{}: cannot list the keyboards: {e}", self.id);
                return;
            }
        };
        for seat in &mut self.seats {
            match found.iter().find(|b| b.id == seat.at.id) {
                Some(at) if at.arrived != seat.at.arrived => seat.start_over(at.clone()),
                Some(_) => seat.there = true,
                None if !seat.there => {}
                // Left out but not gone: it stays as it is.
                None if self.bus.still_there(&hid, &seat.at).unwrap_or(false) => {}
                None => seat.gone(),
            }
        }
        for at in found {
            if !self.seats.iter().any(|s| s.at.id == at.id) {
                self.seats.push(Seat::new(at));
            }
        }
        for i in 0..self.seats.len() {
            let seat = &self.seats[i];
            if seat.there
                && seat.light.is_none()
                && seat.refused.is_none()
                && let Err(e) = self.greet(i, &hid)
            {
                log::debug!("{}: a keyboard cannot be opened: {e}", self.id);
            }
        }
    }

    fn greet(&mut self, i: usize, hid: &LightHid) -> io::Result<()> {
        let at = &self.seats[i].at;
        let mut asking = self.bus.open(hid, at)?;
        let greeting = asking.ask(|port| self.brand.greet(at, port))?;
        let seat = &mut self.seats[i];
        match greeting {
            Greeting::Known(model) => {
                // What was read before the first write is its own light; what it says now may be ours.
                if !seat.changed {
                    seat.model = Some(model);
                }
                seat.light = Some(asking.known());
            }
            Greeting::Refused(why) => {
                log::info!("{}: a keyboard is left alone: {why}", self.id);
                seat.refused = Some(why);
            }
        }
        self.number(i);
        Ok(())
    }

    /// The board keeps the number it had, unless another that is there has it by now: then the lowest that none has of
    /// its slug or its USB id.
    fn number(&mut self, i: usize) {
        let own = &self.seats[i];
        let taken = |n: u32| {
            self.seats.iter().enumerate().any(|(j, other)| {
                j != i
                    && other.there
                    && other.greeted()
                    && other.number == n
                    && (other.slug() == own.slug() || other.at.app.model == own.at.app.model)
            })
        };
        if taken(own.number) {
            let free = (0..).find(|&n| !taken(n)).unwrap_or_default();
            self.seats[i].number = free;
        }
    }
}

impl<H: HidBrand> Provider for HidProvider<H> {
    fn devices(&mut self) -> Result<Vec<DeviceInfo>, ProviderError> {
        self.look();
        let open = self.seats.iter().filter(|s| s.there && s.light.is_some());
        Ok(open
            .filter_map(|seat| {
                let model = seat.model.as_ref()?;
                Some(DeviceInfo {
                    id: seat.id(self.id),
                    name: model.name.into(),
                    usb: seat.at.app.model,
                    serial: None,
                    index: seat.number,
                    layout: model.layout.into(),
                    layout_status: model.status,
                    caps: Capabilities {
                        lighting: Lighting::PerKey,
                        max_fps: model.max_fps,
                    },
                })
            })
            .collect())
    }

    fn refused(&self) -> Vec<RefusedBoard> {
        let there = self.seats.iter().filter(|s| s.there);
        there
            .filter_map(|seat| {
                Some(RefusedBoard {
                    id: seat.id(self.id),
                    name: format!("{} keyboard", self.name),
                    usb: seat.at.app.model,
                    why: seat.refused.clone()?,
                })
            })
            .collect()
    }

    fn matrix(&self, dev: &DeviceId) -> Option<(u8, u8)> {
        let seat = self
            .seats
            .iter()
            .find(|s| s.there && s.id(self.id) == *dev)?;
        seat.model.as_ref().map(|m| m.matrix)
    }

    fn write_frame(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
    ) -> Result<(), ProviderError> {
        if frame.len() != layout.keys.len() {
            return Err(ProviderError::FrameSize {
                expected: layout.keys.len(),
                got: frame.len(),
            });
        }
        let seat = find(&mut self.seats, self.id, dev)?;
        seat.write(|board, link| self.brand.show(board, link, layout, frame))
    }

    /// [`Self::devices`] looks anew each time.
    fn rescan(&mut self) -> Result<(), ProviderError> {
        Ok(())
    }

    fn restore(&mut self, dev: &DeviceId) -> Result<(), ProviderError> {
        let seat = find(&mut self.seats, self.id, dev)?;
        if seat.changed {
            seat.write(|board, link| self.brand.restore(board, link))?;
            seat.changed = false;
        }
        Ok(())
    }

    fn release(&mut self) {
        for seat in &mut self.seats {
            if seat.changed
                && seat.light.is_some()
                && seat
                    .write(|board, link| self.brand.restore(board, link))
                    .is_ok()
            {
                seat.changed = false;
            }
            seat.light = None;
        }
    }
}

impl<H: HidBrand> Drop for HidProvider<H> {
    fn drop(&mut self) {
        self.release();
    }
}
