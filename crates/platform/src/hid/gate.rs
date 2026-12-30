//! Which interfaces may be opened for light.

use std::io;

use led_core::{AppId, BoardId, HidAsking, HidBoard, HidBus, LightHid, SendBy};

use super::{
    claim::{Use, claim},
    link::{Link, Missed, Missing, Wire},
};

/// The HID devices of the system, as light needs them.
pub(crate) trait Bus: Sync {
    type Wire: Wire;
    /// The USB ids of the devices plugged in, one for each device.
    fn devices(&self) -> io::Result<Vec<(u16, u16)>>;
    /// The HID collections of the devices with these ids, as far as they can be looked at.
    fn collections(&self, ids: &[(u16, u16)]) -> io::Result<Vec<Collection>>;
    fn open(&self, collection: &Collection, send: SendBy) -> io::Result<Self::Wire>;
}

/// A HID collection that is present.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Collection {
    pub path: String,
    pub usb: (u16, u16),
    pub usage_page: u16,
    pub usage: u16,
    pub input_report: u16,
    pub output_report: u16,
    pub feature_report: u16,
    /// The USB device it belongs to, if the system says.
    pub device: Option<u32>,
    /// When that device arrived: a later time after a replug. 0 if the system does not say.
    pub arrived: u64,
}

/// A [`HidBus`] over a [`Bus`].
pub(crate) struct Gate<B> {
    bus: B,
    missed: Missed,
}

impl<B: Bus> Gate<B> {
    pub fn new(bus: B) -> Self {
        Self {
            bus,
            missed: Missed::default(),
        }
    }

    /// The interfaces that may be opened now, each with the listed id it has.
    fn passing(&self, hid: &LightHid) -> io::Result<Vec<(AppId, Collection)>> {
        let devices = self.bus.devices()?;
        self.missed.forget_gone(&devices);
        let there: Vec<_> = hid
            .hid
            .boards
            .iter()
            .map(|b| b.usb)
            .filter(|id| devices.contains(id))
            .collect();
        // With none of them plugged in no interface is even looked at.
        let found = match there.is_empty() {
            true => Vec::new(),
            false => self.bus.collections(&there)?,
        };
        let mut out = Vec::new();
        for app in hid.hid.boards {
            let boards = devices.iter().filter(|&&id| id == app.usb).count();
            let fitting: Vec<_> = found
                .iter()
                .filter(|c| c.usb == app.usb && fits(hid, c))
                .collect();
            if fitting.len() != boards || !one_to_a_board(&fitting) {
                log::debug!(
                    "{:04x}:{:04x}: {boards} boards and {} interfaces, none is opened",
                    app.usb.0,
                    app.usb.1,
                    fitting.len()
                );
                continue;
            }
            out.extend(fitting.into_iter().map(|c| (*app, c.clone())));
        }
        Ok(out)
    }
}

/// Whether the collection has the whole shape that `hid` gives.
fn fits(hid: &LightHid, c: &Collection) -> bool {
    let shape = &hid.hid;
    (c.usage_page, c.usage) == (shape.usage_page, shape.usage)
        && (c.input_report, c.feature_report) == (shape.input_report, shape.feature_report)
        && match hid.send {
            SendBy::Feature => true,
            SendBy::Output { report } => c.output_report == report,
        }
}

/// Whether no two of these are of one board. Of several, each has to be known to be of its own.
fn one_to_a_board(collections: &[&Collection]) -> bool {
    collections.len() < 2
        || collections.iter().enumerate().all(|(at, c)| {
            c.device.is_some() && collections[..at].iter().all(|o| o.device != c.device)
        })
}

impl<B: Bus> HidBus for Gate<B> {
    fn boards(&self, hid: &LightHid) -> io::Result<Vec<HidBoard>> {
        let mut boards: Vec<_> = self
            .passing(hid)?
            .into_iter()
            .map(|(app, c)| HidBoard {
                app,
                id: BoardId::new(&c.path),
                arrived: c.arrived,
            })
            .collect();
        boards.sort_by(|a, b| a.id.cmp(&b.id));
        // An id listed twice is still one board.
        boards.dedup_by(|a, b| a.id == b.id);
        Ok(boards)
    }

    fn still_there(&self, hid: &LightHid, board: &HidBoard) -> io::Result<bool> {
        // Whether it may be opened is not asked: only whether it has left.
        let collections = self.bus.collections(&[board.app.usb])?;
        Ok(collections.iter().any(|c| {
            c.usb == board.app.usb
                && fits(hid, c)
                && BoardId::new(&c.path) == board.id
                && c.arrived == board.arrived
        }))
    }

    fn open(&self, hid: &LightHid, board: &HidBoard) -> io::Result<HidAsking> {
        // Looked at again: what was there when the board was listed may have changed.
        let (_, collection) = self
            .passing(hid)?
            .into_iter()
            .find(|(app, c)| *app == board.app && BoardId::new(&c.path) == board.id)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "no such board may be opened")
            })?;
        let name = Missing::of(&collection);
        if self.missed.has(&name) {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "it missed a deadline and has not been plugged in again",
            ));
        }
        // Before the interface is opened: a second writer does not even get a handle.
        let claim = claim(&collection.path, Use::Light)?;
        let wire = self.bus.open(&collection, hid.send)?;
        let length = match hid.send {
            SendBy::Feature => hid.hid.feature_report,
            SendBy::Output { report } => report,
        };
        let missed = self.missed.clone();
        let link = Link::new(wire, claim, length.into(), hid.answer, missed, name);
        Ok(HidAsking::new(Box::new(link)))
    }
}
