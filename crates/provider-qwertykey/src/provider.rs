//! `Provider` for the QwertyKey boards.

use led_core::{
    DeviceId, DeviceInfo, Layout, LayoutStatus, Provider, ProviderError,
    color::Rgb,
    provider::{Capabilities, LayoutChoice, LibraryRef, Lighting, ProviderFactory, UsbMatch},
    test_board::TestBoard,
};

use crate::{
    board::{Board, Changes, Way},
    gate::{self, PIDS, VID},
    hid::HidBus,
    layout::{LAYOUT_ID, load_layout_or_generic},
    link::{Bus, Found, Location},
    slots::{self, COLS, ROWS},
    trace::Trace,
};

pub(crate) const ID: &str = "qwertykey-hid";
/// Frames per second the daemon may render. Unmeasured on hardware: the test reports the real timings.
const MAX_FPS: u16 = 30;
/// Times a board that does not answer is asked for its model before it is listed without one. Until then it is not
/// listed: its id says which model it is, and must not change because one question went unanswered.
const IDENTIFY_TRIES: u8 = 3;

/// What outlives the handle of a board: for a rescan, and for a board that left with our settings saved in it.
struct Carried {
    at: Location,
    way: Way,
    changes: Changes,
    tries: u8,
}

pub(crate) struct Slot {
    pub board: Board,
    tries: u8,
}

impl Slot {
    /// It has a slug and index, so it has an id.
    fn listed(&self) -> bool {
        !self.board.slug.is_empty()
    }
}

pub struct QwertyKeyProvider {
    pub(crate) bus: Box<dyn Bus>,
    pub(crate) boards: Vec<Slot>,
    pub(crate) trace: Trace,
    carried: Vec<Carried>,
}

impl QwertyKeyProvider {
    pub(crate) fn new(bus: Box<dyn Bus>) -> Self {
        Self {
            bus,
            boards: Vec::new(),
            trace: Trace::default(),
            carried: Vec::new(),
        }
    }

    pub(crate) fn index_of(&self, id: &DeviceId) -> Result<usize, ProviderError> {
        self.boards
            .iter()
            .position(|s| s.listed() && &device_id(&s.board) == id)
            .ok_or_else(|| ProviderError::UnknownDevice(id.clone()))
    }

    /// Drops a board that failed or left.
    pub(crate) fn lose(&mut self, index: usize) -> ProviderError {
        let slot = self.boards.remove(index);
        if slot.board.changes.saved_in_board() {
            self.carry(&slot);
        }
        ProviderError::Disconnected
    }

    fn carry(&mut self, slot: &Slot) {
        let board = &slot.board;
        self.carried.retain(|c| c.at != board.at);
        self.carried.push(Carried {
            at: board.at.clone(),
            way: board.way,
            changes: board.changes,
            tries: slot.tries,
        });
    }

    /// Opens the boards that came and drops those that left. Sends nothing but the question for the model.
    fn refresh(&mut self) -> Result<(), ProviderError> {
        let found: Vec<Found> = self
            .bus
            .list()?
            .into_iter()
            .filter(|f| gate::check(&f.collection).is_ok())
            .collect();
        let mut index = 0;
        while index < self.boards.len() {
            if found.iter().any(|f| f.at == self.boards[index].board.at) {
                index += 1;
            } else {
                self.lose(index);
            }
        }
        for found in &found {
            match self.boards.iter().position(|s| s.board.at == found.at) {
                Some(at) => {
                    let slot = &mut self.boards[at];
                    if slot.board.text.is_none() && slot.tries < IDENTIFY_TRIES {
                        slot.tries += 1;
                        if slot.board.identify(&mut self.trace).is_err() {
                            self.lose(at);
                        } else {
                            self.list_if_named(at);
                        }
                    }
                }
                None => self.open(found),
            }
        }
        Ok(())
    }

    fn open(&mut self, found: &Found) {
        let port = match self.bus.open(found) {
            Ok(port) => port,
            Err(e) => {
                log::warn!("cannot open the keyboard: {e}");
                return;
            }
        };
        let mut board = Board::new(found.at.clone(), found.collection.pid, port);
        if let Err(e) = board.identify(&mut self.trace) {
            log::warn!("cannot talk to the keyboard: {e}");
            return;
        }
        let mut tries = 1;
        if let Some(at) = self.carried.iter().position(|c| c.at == board.at) {
            let carried = self.carried.remove(at);
            (board.way, board.changes) = (carried.way, carried.changes);
            tries = carried.tries.saturating_add(1);
        }
        self.boards.push(Slot { board, tries });
        self.list_if_named(self.boards.len() - 1);
    }

    /// Gives board `at` its slug and index, once it said its model or will not be asked again.
    fn list_if_named(&mut self, at: usize) {
        let slot = &self.boards[at];
        if slot.listed() || (slot.board.text.is_none() && slot.tries < IDENTIFY_TRIES) {
            return;
        }
        let slug = if slot.board.known() {
            "qk61he"
        } else {
            "other"
        };
        let index = (0..)
            .find(|i| {
                !self
                    .boards
                    .iter()
                    .any(|s| s.board.slug == slug && s.board.index == *i)
            })
            .unwrap_or_default();
        let board = &mut self.boards[at].board;
        (board.slug, board.index) = (slug, index);
    }

    fn write(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
    ) -> Result<(), ProviderError> {
        let index = self.index_of(dev)?;
        if frame.len() != layout.keys.len() {
            return Err(ProviderError::FrameSize {
                expected: layout.keys.len(),
                got: frame.len(),
            });
        }
        let colours = slots::from_frame(layout, frame);
        match self.boards[index].board.show(&mut self.trace, &colours) {
            Ok(()) => Ok(()),
            Err(e) => {
                log::warn!("writing to the keyboard failed: {e}");
                Err(self.lose(index))
            }
        }
    }
}

pub(crate) fn device_id(board: &Board) -> DeviceId {
    DeviceId(format!("qwertykey:{}:{}", board.slug, board.index))
}

fn info(board: &Board) -> DeviceInfo {
    let known = board.known();
    let (name, layout, status) = if known {
        ("QK61 HE Phantom", LAYOUT_ID.to_owned(), LayoutStatus::Exact)
    } else {
        (
            "QwertyKey keyboard",
            Layout::generic_grid(ROWS, COLS).id,
            LayoutStatus::Unknown,
        )
    };
    DeviceInfo {
        id: device_id(board),
        name: name.into(),
        usb: (VID, board.pid),
        // The keyboard has one; it is never asked for.
        serial: None,
        index: board.index,
        layout,
        layout_status: status,
        caps: Capabilities {
            lighting: Lighting::PerKey,
            max_fps: MAX_FPS,
        },
    }
}

impl Provider for QwertyKeyProvider {
    fn devices(&mut self) -> Result<Vec<DeviceInfo>, ProviderError> {
        self.refresh()?;
        let listed = self.boards.iter().filter(|s| s.listed());
        Ok(listed.map(|s| info(&s.board)).collect())
    }

    fn layout(&self, id: &str) -> Option<Layout> {
        load_layout_or_generic(id)
    }

    fn layout_choices(&self, dev: &DeviceId) -> Vec<LayoutChoice> {
        let Ok(index) = self.index_of(dev) else {
            return Vec::new();
        };
        let id = info(&self.boards[index].board).layout;
        load_layout_or_generic(&id)
            .map(|l| LayoutChoice {
                id: l.id,
                name: l.name,
                variant: l.variant,
                verified: l.verified,
            })
            .into_iter()
            .collect()
    }

    fn write_frame(
        &mut self,
        dev: &DeviceId,
        layout: &Layout,
        frame: &[Rgb],
    ) -> Result<(), ProviderError> {
        self.write(dev, layout, frame)
    }

    fn rescan(&mut self) -> Result<(), ProviderError> {
        for slot in std::mem::take(&mut self.boards) {
            self.carry(&slot);
        }
        self.refresh()?;
        // What a board that left did not save is gone with it.
        self.carried.retain(|c| c.changes.saved_in_board());
        Ok(())
    }

    fn restore(&mut self, dev: &DeviceId) -> Result<(), ProviderError> {
        let index = self.index_of(dev)?;
        match self.boards[index].board.restore(&mut self.trace) {
            Ok(()) => Ok(()),
            Err(e) => {
                log::warn!("restoring the keyboard's lighting failed: {e}");
                Err(self.lose(index))
            }
        }
    }

    fn release(&mut self) {
        for mut slot in std::mem::take(&mut self.boards) {
            if let Err(e) = slot.board.restore(&mut self.trace) {
                log::warn!("restoring the keyboard's lighting failed: {e}");
            }
        }
        self.carried.clear();
    }

    fn test_board(&mut self) -> Option<&mut dyn TestBoard> {
        Some(self)
    }
}

impl Drop for QwertyKeyProvider {
    fn drop(&mut self) {
        self.release();
    }
}

struct QwertyKeyFactory {
    /// The stand-in keyboard of a test; `None` for the real one.
    #[cfg(any(test, debug_assertions))]
    fake: Option<crate::fake::FakeKeyboard>,
}

static FACTORY: QwertyKeyFactory = QwertyKeyFactory {
    #[cfg(any(test, debug_assertions))]
    fake: None,
};

/// The factory the daemon registers. In a debug build, `LED_SETTER_FAKE_QK61=1` makes it drive a keyboard that exists
/// only in software, and no real one.
pub const fn factory() -> &'static dyn ProviderFactory {
    &FACTORY
}

#[cfg(any(test, debug_assertions))]
pub(crate) fn fake_factory(fake: crate::fake::FakeKeyboard) -> &'static dyn ProviderFactory {
    Box::leak(Box::new(QwertyKeyFactory { fake: Some(fake) }))
}

impl QwertyKeyFactory {
    #[cfg(any(test, debug_assertions))]
    fn fake(&self) -> Option<&crate::fake::FakeKeyboard> {
        match &self.fake {
            Some(fake) => Some(fake),
            None => crate::fake::from_env(),
        }
    }
}

const fn exact(pid: u16) -> UsbMatch {
    UsbMatch {
        vid: VID,
        pid,
        pid_mask: 0xFFFF,
    }
}

static USB_MATCHES: [UsbMatch; 4] = [
    exact(PIDS[0]),
    exact(PIDS[1]),
    exact(PIDS[2]),
    exact(PIDS[3]),
];

impl ProviderFactory for QwertyKeyFactory {
    fn id(&self) -> &'static str {
        ID
    }

    fn usb_matches(&self) -> &'static [UsbMatch] {
        &USB_MATCHES
    }

    fn needs_library(&self) -> bool {
        false
    }

    fn load_builtin(&self) -> Result<Box<dyn Provider>, ProviderError> {
        #[cfg(any(test, debug_assertions))]
        if let Some(fake) = self.fake() {
            return Ok(Box::new(QwertyKeyProvider::new(fake.bus())));
        }
        Ok(Box::new(QwertyKeyProvider::new(Box::new(HidBus))))
    }

    fn virtual_usb(&self) -> Option<Vec<(u16, u16)>> {
        #[cfg(any(test, debug_assertions))]
        return self.fake().map(|fake| fake.usb());
        #[cfg(not(any(test, debug_assertions)))]
        None
    }

    fn load(&self, _: &LibraryRef) -> Result<Box<dyn Provider>, ProviderError> {
        self.load_builtin()
    }
}

#[cfg(test)]
mod tests {
    use led_core::KeyId;

    use super::*;
    use crate::{
        fake::FakeKeyboard,
        packet::{CMD_COLOURS, CMD_LIGHTING},
    };

    fn open(fake: &FakeKeyboard) -> (Box<dyn Provider>, DeviceId, Layout) {
        let mut provider = fake.factory().load_builtin().unwrap();
        let info = provider.devices().unwrap().remove(0);
        let layout = provider.layout(&info.layout).unwrap();
        (provider, info.id, layout)
    }

    /// The reports written since `from`, as their command and, for a page write, the page.
    fn sent(fake: &FakeKeyboard, from: usize) -> Vec<(u8, u8)> {
        fake.written()[from..]
            .iter()
            .map(|r| (r[1], if r[1] == CMD_COLOURS { r[4] } else { 0 }))
            .collect()
    }

    fn frame(layout: &Layout, key: KeyId) -> Vec<Rgb> {
        let mut frame = vec![Rgb::BLACK; layout.keys.len()];
        frame[layout.index_of(key).unwrap()] = Rgb::new(255, 0, 0);
        frame
    }

    #[test]
    fn frames_send_what_changed_and_restore_puts_the_mode_back_once() {
        let fake = FakeKeyboard::default();
        let (mut provider, dev, layout) = open(&fake);
        let asked = fake.written().len();
        provider.restore(&dev).unwrap();
        assert_eq!(fake.written().len(), asked, "nothing changed yet");

        provider
            .write_frame(&dev, &layout, &frame(&layout, KeyId::Escape))
            .unwrap();
        assert_eq!(fake.lit(), [(22, Rgb::new(255, 0, 0))]);
        // The lighting is read before the first change, then every page goes.
        let mut all = vec![(CMD_LIGHTING, 0)];
        all.extend((0..8).map(|page| (CMD_COLOURS, page)));
        assert_eq!(sent(&fake, asked), all);

        let from = fake.written().len();
        provider
            .write_frame(&dev, &layout, &frame(&layout, KeyId::Escape))
            .unwrap();
        assert_eq!(sent(&fake, from), [], "the same frame is not sent again");
        provider
            .write_frame(&dev, &layout, &frame(&layout, KeyId::KeyQ))
            .unwrap();
        // Page 1 lost Escape, page 2 gained Q, page 7 makes the keyboard show them.
        assert_eq!(
            sent(&fake, from),
            [(CMD_COLOURS, 1), (CMD_COLOURS, 2), (CMD_COLOURS, 7)]
        );

        let from = fake.written().len();
        provider.restore(&dev).unwrap();
        provider.restore(&dev).unwrap();
        drop(provider);
        assert_eq!(sent(&fake, from), [(CMD_LIGHTING, 0)]);
        assert_eq!(fake.mode(), 5);
    }

    /// Command 7 saves the selected set too, and after our pages that is ours: dark after the next replug.
    #[test]
    fn a_board_in_its_custom_mode_keeps_its_own_set_selected() {
        let fake = FakeKeyboard::default();
        fake.set_mode(crate::packet::CUSTOM_MODE);
        let (mut provider, dev, layout) = open(&fake);
        let asked = fake.written().len();
        for way in [0, 1] {
            provider.test_board().unwrap().set_way(&dev, way).unwrap();
            provider
                .write_frame(&dev, &layout, &frame(&layout, KeyId::Escape))
                .unwrap();
            assert_eq!(fake.lit(), [(22, Rgb::new(255, 0, 0))]);
        }
        provider.restore(&dev).unwrap();
        let writes = fake.written();
        assert!(
            writes[asked..]
                .iter()
                .all(|r| r[1] != CMD_LIGHTING || r[2] == 1),
            "command 7 only ever read"
        );
        assert_eq!(fake.saved_selection(), 0);
        // The stand-in's set 0 counts up byte by byte.
        assert_eq!(fake.lit()[1], (1, Rgb::new(3, 4, 5)));
    }

    #[test]
    fn a_replugged_board_gets_the_whole_frame_again() {
        let fake = FakeKeyboard::default();
        let (mut provider, dev, layout) = open(&fake);
        let escape = frame(&layout, KeyId::Escape);
        provider.write_frame(&dev, &layout, &escape).unwrap();
        fake.set_plugged(false);
        fake.set_plugged(true);
        assert_eq!(fake.lit(), []);
        provider.rescan().unwrap();
        provider.write_frame(&dev, &layout, &escape).unwrap();
        assert_eq!(fake.lit(), [(22, Rgb::new(255, 0, 0))]);
        // An unplugged board is dropped, not waited for.
        fake.set_plugged(false);
        assert!(matches!(
            provider.write_frame(&dev, &layout, &frame(&layout, KeyId::KeyQ)),
            Err(ProviderError::Disconnected)
        ));
        assert_eq!(provider.devices().unwrap(), []);
    }

    #[test]
    fn a_board_is_listed_only_once_it_said_its_model() {
        let fake = FakeKeyboard::default();
        fake.set_info("");
        let mut provider = fake.factory().load_builtin().unwrap();
        assert_eq!(
            provider.devices().unwrap(),
            [],
            "its id would say another model"
        );
        fake.set_info("W669,01,KB,ML,CK61USQMHMHEARGB,V3.22.04");
        assert_eq!(provider.devices().unwrap()[0].id.0, "qwertykey:qk61he:0");
    }
    #[test]
    fn another_model_on_these_ids_is_listed_and_never_written() {
        let fake = FakeKeyboard::default();
        fake.set_info("W669,01,KB,ML,QK61USQMJDLHEARGB,V3.22.03");
        let (mut provider, dev, layout) = open(&fake);
        let info = provider.devices().unwrap().remove(0);
        assert_eq!(
            (info.name.as_str(), info.layout.as_str(), info.layout_status),
            ("QwertyKey keyboard", "generic-6x22", LayoutStatus::Unknown)
        );
        let asked = fake.written().len();
        let white = vec![Rgb::WHITE; layout.keys.len()];
        provider.write_frame(&dev, &layout, &white).unwrap();
        provider.restore(&dev).unwrap();
        assert_eq!(fake.written().len(), asked);
    }
}
