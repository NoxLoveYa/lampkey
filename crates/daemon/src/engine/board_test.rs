//! The keyboard test (`core::board_test`): a board of a provider with [`led_core::Provider::test_board`] gets no
//! profile frame until a user has answered what it shows. Like the layout check it is an engine override: the scene
//! keeps rendering into `live.frame` and nothing of it is written while the test runs, nor after a test that did not
//! pass. [`flow::Flow`] holds the steps and findings, [`report`] words them, and this puts them on the board.

mod flow;
mod report;

use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

use led_core::{
    APP_VERSION, DeviceId, Layout, ProviderError, Rgb,
    board_test::{BoardTestState, TestAnswer, TestOutcome, TestStatus},
    device::Event,
    devices_file::RememberedTest,
    ipc::Response,
    test_board::TestBoard,
};

use self::{
    flow::{Effect, Flow, Picture, STEPS},
    report::Header,
};
use super::{
    Engine,
    devices::{Device, black_frame, hand_back},
    scene::interval,
    store::write_text_atomic,
};
use crate::client::Client;

/// How long the still colour is held with nothing sent.
pub const HOLD: Duration = Duration::from_secs(10);
/// Given to the board between the first write and the reading that checks what it did.
const SETTLE: Duration = Duration::from_millis(300);
/// The wave crosses the board in this long.
const WAVE: Duration = Duration::from_secs(2);

/// One running test.
pub struct Running {
    /// The connection that started it: it alone answers, and the test ends with it.
    owner: Client,
    device: DeviceId,
    header: Header,
    flow: Flow,
    layout: Layout,
    /// Time between two frames of the wave.
    frame_gap: Duration,
    /// Engine time of what comes by itself: the reading, a frame of the wave or the end of the hold.
    due: Option<Duration>,
    /// The report on disk.
    file: Option<PathBuf>,
}

/// A colour wheel; `at` in turns.
fn hue(at: f32) -> Rgb {
    let turn = at.rem_euclid(1.0) * 3.0;
    let up = (turn.fract() * 255.0) as u8;
    let down = 255 - up;
    match turn as u8 {
        0 => Rgb::new(down, up, 0),
        1 => Rgb::new(0, down, up),
        _ => Rgb::new(up, 0, down),
    }
}

fn wave(layout: &Layout, now: Duration) -> Vec<Rgb> {
    let moved = now.as_secs_f32() / WAVE.as_secs_f32();
    let width = layout.size[0].max(1.0);
    layout
        .keys
        .iter()
        .map(|key| hue(key.rect[0] / width - moved))
        .collect()
}

fn status_of(outcome: TestOutcome) -> TestStatus {
    match outcome {
        TestOutcome::Works | TestOutcome::Partly => TestStatus::Passed,
        TestOutcome::NoLight | TestOutcome::OtherModel | TestOutcome::NotSafe => TestStatus::Failed,
        TestOutcome::Stopped => TestStatus::Later,
    }
}

impl Engine {
    fn test_of(&self, device: &DeviceId) -> Option<usize> {
        self.tests.iter().position(|t| &t.device == device)
    }

    /// The provider of device `idx`, when its boards are tested.
    fn test_board(&mut self, idx: usize) -> Option<&mut dyn TestBoard> {
        let slot = self.devices[idx].live.as_ref()?.slot;
        self.slots[slot].provider()?.test_board()
    }

    pub(super) fn start_board_test(&mut self, client: &Client, device: &DeviceId) -> Response {
        let idx = match self.live_index(device) {
            Ok(idx) => idx,
            Err(message) => return Response::Error(message),
        };
        let dev = &self.devices[idx];
        let live = dev.live.as_ref().expect("checked by live_index");
        if live.test.is_none() {
            return Response::Error(format!("{} needs no test", dev.name));
        }
        if !dev.connected() {
            return Response::Error(format!("{} is not connected", dev.name));
        }
        if live.check.is_some() || live.calibration.is_some() {
            return Response::Error("Finish the layout check or the calibration first.".into());
        }
        let running = self.test_of(device);
        if running.is_some_and(|i| self.tests[i].owner.id != client.id) {
            return Response::Error("Another window is testing this keyboard.".into());
        }
        let Some(layout) = self.slots[live.slot]
            .provider()
            .and_then(|p| p.layout(&live.info.layout))
        else {
            return Response::Error(format!("layout {} is missing", live.info.layout));
        };
        let frame_gap = interval(u32::from(live.info.caps.max_fps).max(1));
        let name = dev.name.clone();
        let hold = self.test_hold;
        let Some(board) = self.test_board(idx) else {
            return Response::Error(format!("{name} needs no test"));
        };
        let usb = match board.describe(device) {
            Ok(lines) => lines,
            Err(e) => return Response::Error(format!("cannot start the test: {e}")),
        };
        let keys = layout.keys.iter().map(|k| k.id).collect();
        let flow = Flow::new(keys, board.ways(), hold);
        if let Some(i) = running {
            self.tests.remove(i);
        }
        self.devices[idx].testing = true;
        let file = self
            .logs_dir
            .as_ref()
            .map(|dir| dir.join(report::file_name(&name)));
        self.tests.push(Running {
            owner: client.clone(),
            device: device.clone(),
            header: Header {
                name,
                date: platform::system_info::local_date_time(),
                os: platform::system_info::os_version(),
                usb,
            },
            flow,
            layout,
            frame_gap,
            due: None,
            file,
        });
        let i = self.tests.len() - 1;
        Response::BoardTest(self.test_state(i))
    }

    pub(super) fn answer_board_test(
        &mut self,
        client: &Client,
        device: &DeviceId,
        answer: TestAnswer,
    ) -> Response {
        let Some(i) = self.test_of(device) else {
            return Response::Error("no test is running on this keyboard".into());
        };
        if self.tests[i].owner.id != client.id {
            return Response::Error("Another window is testing this keyboard.".into());
        }
        let now = self.now();
        match self.tests[i].flow.answer(answer, now) {
            Ok(effect) => Response::BoardTest(self.apply(i, effect)),
            Err(message) => Response::Error(message),
        }
    }

    pub(super) fn put_off_board_test(&mut self, client: &Client, device: &DeviceId) -> Response {
        let running = self.test_of(device);
        if running.is_some_and(|i| self.tests[i].owner.id != client.id) {
            return Response::Error("Another window is testing this keyboard.".into());
        }
        let Some(idx) = self.find(device) else {
            return Response::Error(super::requests::unknown(device));
        };
        if let Some(i) = running {
            self.tests.remove(i);
            self.give_back(idx);
        }
        let untested = self.devices[idx]
            .live
            .as_ref()
            .is_some_and(|l| l.test == Some(TestStatus::New));
        if untested {
            self.set_test_status(idx, TestStatus::Later, 0);
        }
        Response::Ok
    }

    /// Ends the override on device `idx`: the board gets its own lighting back, and the profile again if it may.
    fn give_back(&mut self, idx: usize) {
        let dev = &mut self.devices[idx];
        dev.testing = false;
        let connected = dev.connected();
        let Some(live) = dev.live.as_mut() else {
            return;
        };
        live.unsent = true;
        if connected && let Some(provider) = self.slots[live.slot].provider() {
            hand_back(provider, dev);
        }
    }

    fn set_test_status(&mut self, idx: usize, status: TestStatus, way: usize) {
        let Some(live) = self.devices[idx].live.as_mut() else {
            return;
        };
        live.test = Some(status);
        let saved = self.store.set_test(RememberedTest {
            key: live.key.clone(),
            status,
            version: APP_VERSION.to_owned(),
            way: way as u8,
        });
        if let Err(e) = saved {
            log::warn!("cannot keep the keyboard test's result: {e}");
        }
    }

    /// The step of test `i` as a new state, also written to the report on disk.
    fn test_state(&mut self, i: usize) -> BoardTestState {
        self.save_report(i);
        self.test_seq += 1;
        let flow = &self.tests[i].flow;
        BoardTestState::Step {
            step: flow.step(),
            step_no: flow.step_no(),
            steps: STEPS,
            seq: self.test_seq,
        }
    }

    fn traffic(&mut self, device: &DeviceId) -> Vec<String> {
        self.find(device)
            .and_then(|idx| self.test_board(idx))
            .map_or_else(Vec::new, |board| board.traffic())
    }

    fn save_report(&mut self, i: usize) {
        let device = self.tests[i].device.clone();
        let traffic = self.traffic(&device);
        let t = &self.tests[i];
        let Some(path) = &t.file else { return };
        let text = report::running(&t.header, &t.flow, &traffic);
        if let Err(e) = write_text_atomic(path, &text) {
            log::warn!("cannot write {}: {e}", path.display());
        }
    }

    /// Does what the flow of test `i` asks and returns where it is then.
    fn apply(&mut self, i: usize, effect: Effect) -> BoardTestState {
        match effect {
            Effect::Show => {
                self.show_step(i);
                // A board that went while it was written ends the test here, not at the next event.
                match self.connection_of(i) {
                    Some(effect) => self.apply(i, effect),
                    None => self.test_state(i),
                }
            }
            Effect::Restore => {
                if let Some(idx) = self.find(&self.tests[i].device) {
                    let dev = &mut self.devices[idx];
                    let slot = dev.live.as_ref().map(|l| l.slot);
                    if let Some(provider) = slot.and_then(|s| self.slots[s].provider()) {
                        hand_back(provider, dev);
                    }
                }
                self.tests[i].due = None;
                self.test_state(i)
            }
            Effect::ReadBack => {
                let effect = self.read_back(i);
                self.apply(i, effect)
            }
            Effect::End(outcome) => self.end_test(i, outcome),
        }
    }

    /// What the board leaving or coming back means for test `i` now.
    fn connection_of(&mut self, i: usize) -> Option<Effect> {
        let idx = self.find(&self.tests[i].device);
        let connected = idx.is_some_and(|idx| self.devices[idx].connected());
        self.tests[i].flow.connected(connected)
    }

    /// Puts the picture of the step on the board and arms what comes by itself.
    fn show_step(&mut self, i: usize) {
        let now = self.now();
        let t = &mut self.tests[i];
        t.due = match t.flow.stage {
            flow::Stage::Reading => Some(now),
            flow::Stage::Holding { until } => Some(until),
            // A wave that already runs keeps its time.
            _ if t.flow.moving() => t.due.or(Some(now)),
            _ => None,
        };
        let layout = &t.layout;
        let (frame, still) = match t.flow.picture() {
            Picture::Unchanged | Picture::Wave => return,
            Picture::All(colour) => (vec![colour; layout.keys.len()], false),
            Picture::One(key) => {
                let mut frame = black_frame(layout);
                frame.set(layout, key, Rgb::WHITE);
                (frame.into_vec(), false)
            }
            Picture::Still(colour) => (vec![colour; layout.keys.len()], true),
        };
        self.write_test_frame(i, &frame, still);
    }

    /// Writes past the gate that keeps profile frames off the board. `false`: the board is gone.
    fn write_test_frame(&mut self, i: usize, frame: &[Rgb], still: bool) -> bool {
        let Some(idx) = self.find(&self.tests[i].device) else {
            return false;
        };
        let dev = &mut self.devices[idx];
        if !dev.connected() {
            return false;
        }
        let Some(slot) = dev.live.as_ref().map(|l| l.slot) else {
            return false;
        };
        let Some(provider) = self.slots[slot].provider() else {
            return false;
        };
        let t = &mut self.tests[i];
        let moving = t.flow.moving();
        if let Some(board) = provider.test_board() {
            if let Err(e) = board.set_way(&dev.id, t.flow.way as u8) {
                log::warn!("{}: {e}", dev.id);
            }
            // Only the wave's writes are timed.
            board.take_write_times();
        }
        let started = Instant::now();
        let written = if still {
            provider.write_still(&dev.id, &t.layout, frame)
        } else {
            provider.write_frame(&dev.id, &t.layout, frame)
        };
        if moving {
            t.flow.frame_written(started.elapsed());
            if let Some(board) = provider.test_board() {
                t.flow.reports_written(board.take_write_times());
            }
        }
        match written {
            Ok(()) => true,
            Err(ProviderError::Disconnected) => {
                dev.status = led_core::device::DeviceStatus::Disconnected;
                false
            }
            Err(e) => {
                t.flow.write_failed(e.to_string());
                true
            }
        }
    }

    /// The first reading, the one write whose effect on the saved colours is checked, and the second reading.
    fn read_board(&mut self, i: usize) -> Effect {
        let device = self.tests[i].device.clone();
        let Some(idx) = self.find(&device) else {
            return Effect::End(TestOutcome::Stopped);
        };
        // What an earlier run or the profile left on it goes first: the reading is of the board's own lighting.
        let dev = &mut self.devices[idx];
        let slot = dev.live.as_ref().map(|l| l.slot);
        if let Some(provider) = slot.and_then(|s| self.slots[s].provider()) {
            hand_back(provider, dev);
        }
        let read = |engine: &mut Engine| {
            let board = engine.test_board(idx)?;
            board.set_way(&device, 0).ok()?;
            board.read(&device).ok()
        };
        let lost = |engine: &mut Engine| {
            engine.devices[idx].status = led_core::device::DeviceStatus::Disconnected;
            engine
                .connection_of(i)
                .unwrap_or(Effect::End(TestOutcome::Stopped))
        };
        let Some(before) = read(self) else {
            return lost(self);
        };
        let effect = self.tests[i].flow.read_before(before);
        if effect != Effect::Show {
            return effect;
        }
        let red = vec![flow::RED; self.tests[i].layout.keys.len()];
        if !self.write_test_frame(i, &red, false) {
            return lost(self);
        }
        thread::sleep(SETTLE);
        match read(self) {
            Some(after) => self.tests[i].flow.read_after(after),
            None => lost(self),
        }
    }

    fn read_back(&mut self, i: usize) -> Effect {
        let device = self.tests[i].device.clone();
        let reading = self
            .find(&device)
            .and_then(|idx| self.test_board(idx))
            .and_then(|board| board.read(&device).ok());
        match reading {
            Some(reading) => self.tests[i].flow.read_back(reading),
            None => {
                // Gone again while it was read: wait for it once more.
                if let Some(idx) = self.find(&device) {
                    self.devices[idx].status = led_core::device::DeviceStatus::Disconnected;
                }
                Effect::Show
            }
        }
    }

    /// Ends test `i`: the board gets its lighting back, the result is kept and the report written.
    fn end_test(&mut self, i: usize, outcome: TestOutcome) -> BoardTestState {
        self.close_test(i, outcome, true)
    }

    /// Without `keep` the board's status stays as it was.
    fn close_test(&mut self, i: usize, outcome: TestOutcome, keep: bool) -> BoardTestState {
        let traffic = self.traffic(&self.tests[i].device.clone());
        let t = self.tests.remove(i);
        if let Some(idx) = self.find(&t.device) {
            self.give_back(idx);
        }
        if keep && let Some(idx) = self.find(&t.device) {
            let status = status_of(outcome);
            self.set_test_status(idx, status, t.flow.way);
            if status == TestStatus::Passed
                && let Some(board) = self.test_board(idx)
                && let Err(e) = board.set_way(&t.device, t.flow.way as u8)
            {
                log::warn!("{}: {e}", t.device);
            }
        }
        let mut report = report::finished(&t.header, &t.flow, outcome, &traffic);
        if let Some(path) = &t.file {
            match write_text_atomic(path, &report.text) {
                Ok(()) => report.file = Some(path.display().to_string()),
                Err(e) => log::warn!("cannot write {}: {e}", path.display()),
            }
        }
        log::info!("{}: keyboard test ended: {outcome:?}", t.device);
        BoardTestState::Done(Box::new(report))
    }

    fn tell(owner: &Client, device: DeviceId, state: BoardTestState) {
        owner.outbox.push_event(Event::BoardTest { device, state });
    }

    /// Runs after every command: a test whose board left or came back moves on and tells its connection.
    pub(super) fn watch_tests(&mut self) {
        let devices: Vec<DeviceId> = self.tests.iter().map(|t| t.device.clone()).collect();
        for device in devices {
            let Some(i) = self.test_of(&device) else {
                continue;
            };
            if let Some(effect) = self.connection_of(i) {
                let owner = self.tests[i].owner.clone();
                let state = self.apply(i, effect);
                Self::tell(&owner, device, state);
            }
        }
    }

    /// Does what has come due: a reading, a frame of the wave, the end of a hold.
    pub(super) fn run_tests(&mut self) {
        let now = self.now();
        let due: Vec<DeviceId> = self
            .tests
            .iter()
            .filter(|t| t.due.is_some_and(|due| due <= now))
            .map(|t| t.device.clone())
            .collect();
        for device in due {
            let Some(i) = self.test_of(&device) else {
                continue;
            };
            let owner = self.tests[i].owner.clone();
            let state = match self.tests[i].flow.stage {
                flow::Stage::Reading => {
                    self.tests[i].due = None;
                    let effect = self.read_board(i);
                    Some(self.apply(i, effect))
                }
                flow::Stage::Holding { .. } => {
                    self.tests[i].due = None;
                    if self.tests[i].flow.tick(now) {
                        Some(self.test_state(i))
                    } else {
                        None
                    }
                }
                _ if self.tests[i].flow.moving() => {
                    let t = &mut self.tests[i];
                    let next = t.due.unwrap_or(now) + t.frame_gap;
                    // A frame that took longer than its time does not make the ones after it hurry.
                    t.due = Some(if next > now { next } else { now + t.frame_gap });
                    let frame = wave(&t.layout, now);
                    self.write_test_frame(i, &frame, false);
                    None
                }
                _ => {
                    self.tests[i].due = None;
                    None
                }
            };
            if let Some(state) = state {
                Self::tell(&owner, device, state);
            }
        }
    }

    /// The connection `client` closed: nobody can answer its tests.
    pub(super) fn end_tests_of(&mut self, client: u64) {
        while let Some(i) = self.tests.iter().position(|t| t.owner.id == client) {
            self.tests[i]
                .flow
                .cut_off("The window running the test closed");
            self.end_test(i, TestOutcome::Stopped);
        }
    }

    /// The daemon stops. Nobody stopped these tests, so their boards keep the status they had.
    pub(super) fn end_all_tests(&mut self) {
        while !self.tests.is_empty() {
            self.tests[0].flow.cut_off("led-setter quit");
            self.close_test(0, TestOutcome::Stopped, false);
        }
    }

    /// The earliest time a test has something to do.
    pub(super) fn next_test_due(&self) -> Option<Instant> {
        let due = self.tests.iter().filter_map(|t| t.due).min()?;
        Some(self.epoch + due)
    }

    /// The next frame of a wave, which wants the finer clock tick.
    pub(super) fn next_test_frame(&self) -> Option<Instant> {
        let due = self.tests.iter().filter(|t| t.flow.moving());
        Some(self.epoch + due.filter_map(|t| t.due).min()?)
    }
}

impl Device {
    /// Why a layout check or a calibration may not light this board now.
    pub fn lights_refusal(&self) -> Option<&'static str> {
        if self.testing {
            Some("Finish the keyboard test first.")
        } else if !self.may_light() {
            Some("Test this keyboard first.")
        } else {
            None
        }
    }

    /// Profile frames may go to this board: it needs no test, or passed it and none runs.
    pub fn may_light(&self) -> bool {
        !self.testing
            && self
                .live
                .as_ref()
                .and_then(|l| l.test)
                .is_none_or(TestStatus::may_light)
    }
}
