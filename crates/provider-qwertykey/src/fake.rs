//! A keyboard that exists only in software, in debug builds: what the firmware was read to do, at the level of HID
//! reports, so the provider above it is the real one. For tests, and with `LED_SETTER_FAKE_QK61=1` for working on the
//! app without the hardware; the one of the environment variable unplugs itself and comes back once the test has given
//! it its lighting back.

use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

use led_core::{Rgb, provider::ProviderFactory};

use crate::{
    gate::{Collection, PIDS, VID, check},
    link::{Bus, Found, Location, Port},
    packet::{
        CMD_COLOURS, CMD_INFO, CMD_LIGHTING, CUSTOM_MODE, PAGE_SLOTS, PAGES, REPORT_LEN, Report,
    },
    slots::SLOTS,
};

/// Set to anything but `0` to run the app with this keyboard.
pub const ENV: &str = "LED_SETTER_FAKE_QK61";

const PRODUCT: &str = "Stand-in QK61 HE";
const INFO: &str = "W669,01,KB,ML,CK61USQMHMHEARGB,V3.22.04";
/// The path of a real board can hold its serial number; this one stands for that.
const PATH: &str = r"\\?\HID#VID_2E3C&PID_C365#FAKE-SERIAL-0123456789#{fake}";
/// Mode, brightness, speed, colour, background, direction, full colour, off: what the board starts with.
const AT_START: [u8; 12] = [5, 3, 2, 255, 0, 128, 0, 0, 0, 1, 1, 0];
/// The stand-in of the environment variable leaves this long after its lighting was given back, and stays away this
/// long.
const UNPLUG_AFTER: Duration = Duration::from_secs(8);
const UNPLUGGED_FOR: Duration = Duration::from_secs(4);

struct State {
    plugged: bool,
    /// Grows with every replug: a handle of an earlier one is dead.
    generation: u32,
    info: String,
    /// Sets 0 and 1, saved in flash, and set 2 in RAM.
    sets: [[u8; SLOTS * 3]; 3],
    lighting: [u8; 12],
    selected: u8,
    /// Lighting and selected set as saved in flash.
    saved: ([u8; 12], u8),
    replies: VecDeque<[u8; REPORT_LEN]>,
    written: Vec<[u8; REPORT_LEN]>,
    pages_reach_flash: bool,
    replugs_itself: bool,
    leaves_at: Option<Instant>,
    returns_at: Option<Instant>,
}

#[derive(Clone)]
pub struct FakeKeyboard(Arc<Mutex<State>>);

pub(crate) fn from_env() -> Option<&'static FakeKeyboard> {
    static FAKE: OnceLock<Option<FakeKeyboard>> = OnceLock::new();
    FAKE.get_or_init(|| {
        let wanted = std::env::var_os(ENV).is_some_and(|v| !v.is_empty() && v != "0");
        wanted.then(|| {
            log::warn!("{ENV} is set: the QwertyKey keyboard is a stand-in");
            let fake = FakeKeyboard::default();
            fake.state().replugs_itself = true;
            fake
        })
    })
    .as_ref()
}

impl Default for FakeKeyboard {
    fn default() -> Self {
        let mut sets = [[0; SLOTS * 3]; 3];
        // Something of the user's own in the saved sets, so a change would show.
        for (i, byte) in sets[0].iter_mut().enumerate() {
            *byte = (i % 251) as u8;
        }
        sets[1].fill(0x40);
        FakeKeyboard(Arc::new(Mutex::new(State {
            plugged: true,
            generation: 0,
            info: INFO.into(),
            sets,
            lighting: AT_START,
            selected: 0,
            saved: (AT_START, 0),
            replies: VecDeque::new(),
            written: Vec::new(),
            pages_reach_flash: false,
            replugs_itself: false,
            leaves_at: None,
            returns_at: None,
        })))
    }
}

impl FakeKeyboard {
    fn state(&self) -> MutexGuard<'_, State> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if state.leaves_at.is_some_and(|t| now >= t) {
            state.leaves_at = None;
            state.unplug();
            state.returns_at = Some(now + UNPLUGGED_FOR);
        }
        if state.returns_at.is_some_and(|t| now >= t) {
            state.returns_at = None;
            state.plug();
        }
        state
    }

    /// A provider factory that drives this keyboard.
    pub fn factory(&self) -> &'static dyn ProviderFactory {
        crate::provider::fake_factory(self.clone())
    }

    pub(crate) fn bus(&self) -> Box<dyn Bus> {
        Box::new(FakeBus(self.clone()))
    }

    /// The USB ids it shows: none while unplugged.
    pub(crate) fn usb(&self) -> Vec<(u16, u16)> {
        if self.state().plugged {
            vec![(VID, PIDS[0])]
        } else {
            Vec::new()
        }
    }

    pub fn set_plugged(&self, plugged: bool) {
        let mut state = self.state();
        if plugged && !state.plugged {
            state.plug();
        } else if !plugged {
            state.unplug();
        }
    }

    /// The text it answers command 13 with.
    pub fn set_info(&self, info: &str) {
        self.state().info = info.into();
    }

    /// A firmware that saves colour pages in set 0: what the test must notice.
    pub fn set_pages_reach_flash(&self, on: bool) {
        self.state().pages_reach_flash = on;
    }

    /// The user had chosen this lighting mode before.
    #[cfg(test)]
    pub fn set_mode(&self, mode: u8) {
        let mut state = self.state();
        state.lighting[0] = mode;
        state.saved.0[0] = mode;
    }

    /// The colour set its custom mode shows after a replug.
    #[cfg(test)]
    pub fn saved_selection(&self) -> u8 {
        self.state().saved.1
    }

    /// The lighting mode it is in.
    pub fn mode(&self) -> u8 {
        self.state().lighting[0]
    }

    /// The slots that are not dark in the live colours, while it shows them.
    pub fn lit(&self) -> Vec<(usize, Rgb)> {
        let state = self.state();
        if state.lighting[0] != CUSTOM_MODE || state.selected != 2 {
            return Vec::new();
        }
        state.sets[2]
            .as_chunks::<3>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, c)| c.iter().any(|&b| b != 0))
            .map(|(i, c)| (i, Rgb::new(c[0], c[1], c[2])))
            .collect()
    }

    /// Every report written to it, first first.
    pub fn written(&self) -> Vec<[u8; REPORT_LEN]> {
        self.state().written.clone()
    }
}

impl State {
    fn unplug(&mut self) {
        self.plugged = false;
        self.generation += 1;
        self.replies.clear();
    }

    fn plug(&mut self) {
        self.plugged = true;
        (self.lighting, self.selected) = self.saved;
        self.sets[2] = [0; SLOTS * 3];
    }

    fn reply(&mut self, data: &[u8]) {
        let mut report = [0; REPORT_LEN];
        report[0] = 1;
        report[1..=data.len()].copy_from_slice(data);
        self.replies.push_back(report);
    }

    fn receive(&mut self, report: &[u8; REPORT_LEN]) {
        self.written.push(*report);
        let data = &report[1..];
        match data[0] {
            CMD_INFO => {
                let mut date = [0; 30];
                date[..5].copy_from_slice(&[CMD_INFO, 0, 0, 1, 20]);
                date[5..25].copy_from_slice(b"Jan  1 2026 00:00:00");
                self.reply(&date);
                let mut text = [0; 55];
                text[..5].copy_from_slice(&[CMD_INFO, 0, 0, 0, 50]);
                let len = self.info.len().min(50);
                text[5..5 + len].copy_from_slice(&self.info.as_bytes()[..len]);
                self.reply(&text);
            }
            CMD_LIGHTING if data[1] == 1 => {
                let mut out = [0; 17];
                out[..5].copy_from_slice(&[CMD_LIGHTING, 1, 0, 0, 12]);
                out[5..].copy_from_slice(&self.lighting);
                self.reply(&out);
            }
            CMD_LIGHTING => {
                self.lighting.copy_from_slice(&data[5..17]);
                self.saved = (self.lighting, self.selected);
                if self.replugs_itself && self.lighting == AT_START {
                    self.leaves_at = Some(Instant::now() + UNPLUG_AFTER);
                }
            }
            CMD_COLOURS => match data[1] {
                32 => {
                    let selected = self.selected;
                    self.reply(&[CMD_COLOURS, selected]);
                }
                code @ (128 | 129) => {
                    let set = usize::from(code - 128);
                    for page in 0..PAGES {
                        let start = page * PAGE_SLOTS * 3;
                        let colours = &self.sets[set]
                            [start..self.sets[set].len().min(start + PAGE_SLOTS * 3)];
                        let mut out = vec![CMD_COLOURS, code, 0, page as u8, colours.len() as u8];
                        out.extend_from_slice(colours);
                        self.reply(&out);
                    }
                }
                2 => {
                    let page = usize::from(data[3]);
                    let len = usize::from(data[4]);
                    let start = page * PAGE_SLOTS * 3;
                    let to = if self.pages_reach_flash {
                        [2, 0]
                    } else {
                        [2, 2]
                    };
                    for set in to {
                        self.sets[set][start..start + len].copy_from_slice(&data[5..5 + len]);
                    }
                    if page + 1 >= PAGES {
                        self.lighting[0] = CUSTOM_MODE;
                        self.selected = 2;
                    }
                    self.reply(&[CMD_COLOURS, 2, 0, 0, 0]);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

struct FakeBus(FakeKeyboard);

impl Bus for FakeBus {
    fn list(&mut self) -> io::Result<Vec<Found>> {
        if !self.0.state().plugged {
            return Ok(Vec::new());
        }
        let collection = |usage_page, usage, input_len, output_len| Found {
            collection: Collection {
                vid: VID,
                pid: PIDS[0],
                version: 0x0100,
                product: PRODUCT.into(),
                usage_page,
                usage,
                input_len,
                output_len,
                feature_len: 0,
            },
            at: Location(PATH.encode_utf16().chain([usage_page, usage]).collect()),
        };
        Ok(vec![
            collection(0x0001, 0x0006, 9, 2),
            collection(0xFF1B, 0x0091, 64, 64),
            collection(0x000C, 0x0001, 3, 0),
        ])
    }

    fn open(&mut self, found: &Found) -> io::Result<Box<dyn Port>> {
        check(&found.collection).map_err(|r| io::Error::other(format!("{r:?}")))?;
        Ok(Box::new(FakePort {
            generation: self.0.state().generation,
            keyboard: self.0.clone(),
        }))
    }
}

struct FakePort {
    keyboard: FakeKeyboard,
    generation: u32,
}

impl FakePort {
    fn live(&self) -> io::Result<MutexGuard<'_, State>> {
        let state = self.keyboard.state();
        if state.plugged && state.generation == self.generation {
            Ok(state)
        } else {
            Err(io::ErrorKind::NotConnected.into())
        }
    }
}

impl Port for FakePort {
    fn write(&mut self, report: &Report, _: Duration) -> io::Result<()> {
        self.live()?.receive(report.bytes());
        Ok(())
    }

    /// A reply is there at once or never comes, so this never waits.
    fn read(&mut self, into: &mut [u8; REPORT_LEN], _: Duration) -> io::Result<bool> {
        let reply = self.live()?.replies.pop_front();
        Ok(reply.inspect(|r| *into = *r).is_some())
    }

    fn flush(&mut self) {
        if let Ok(mut state) = self.live() {
            state.replies.clear();
        }
    }
}
