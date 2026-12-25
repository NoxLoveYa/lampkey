//! The calibration override (`docs/SWITCHES.md` §5.2, §7): while the GUI's calibration dialog is open the board
//! shows a test pattern (nine blocks, `core::switches::cal_blocks`, or one white on every key) and nothing else,
//! ignoring the user's brightness and the stored correction. Like the layout check it is an engine override: the scene keeps
//! rendering into `live.frame` (corrected as always) and nothing is written until the override ends, then the
//! next frame is the active profile.
//!
//! [`Calibration`] is pure bookkeeping on the engine clock (a `Duration`), so the pacing is tested with made-up
//! times. The board never flashes: a new pattern cross-fades over [`FADE`] and the sliders move the colours in
//! place at 30 frames/s at most. The only timers are the next frame of a fade or a slider update, and the idle
//! deadline; a settled pattern has no frame timer.

use std::time::{Duration, Instant};

use led_core::{
    DeviceId, Frame, KeyId, Layout, Rgb,
    ipc::{CAL_CHECK_RUNNING, CAL_NO_LETTERS, CAL_OTHER_WINDOW, Response},
    switches::{
        CELLS, CalibrationPattern, NEUTRAL, cal_blocks, cal_blocks_usable, check_plain, test_white,
    },
};

use super::{
    Engine, Slot,
    devices::{Device, Live, restore_board, write},
    requests::unknown,
    scene::{REACTIVE_FPS, interval},
};
use crate::client::Client;

/// The cross-fade between two patterns.
pub const FADE: Duration = Duration::from_millis(280);
/// A calibration with no request for this long ends.
pub const IDLE: Duration = Duration::from_secs(10 * 60);
/// Most frames a second that follow the sliders.
const SLIDER_FPS: u32 = 30;

/// The frame of `pattern` on `layout`: each block of `blocks` in its colour and every other key off, or all keys in
/// the one white of the result step. The `plain` keys show the uncorrected white to compare with; a block keeps its
/// colour, or a candidate would be missing.
fn pattern_frame(
    layout: &Layout,
    blocks: &[Vec<KeyId>; CELLS],
    pattern: &CalibrationPattern,
    plain: &[KeyId],
) -> Vec<Rgb> {
    let one_white = matches!(pattern, CalibrationPattern::Uniform { .. });
    let colors = pattern.colors();
    let mut frame = Frame::for_layout(layout, if one_white { colors[0] } else { Rgb::BLACK });
    for &key in plain {
        frame.set(layout, key, test_white(NEUTRAL));
    }
    if !one_white {
        for (keys, color) in blocks.iter().zip(colors) {
            for &key in keys {
                frame.set(layout, key, color);
            }
        }
    }
    frame.into_vec()
}

fn lerp(from: &[Rgb], to: &[Rgb], p: f32) -> Vec<Rgb> {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * p).round() as u8;
    from.iter()
        .zip(to)
        .map(|(a, b)| Rgb::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b)))
        .collect()
}

/// What the board shows during a calibration and when it needs the next frame.
pub struct Calibration {
    /// The GUI connection that started it.
    pub client: u64,
    /// Where the running fade started: what the board showed when it began.
    from: Vec<Rgb>,
    /// The pattern asked for last.
    to: Vec<Rgb>,
    /// What the last write put on the board.
    shown: Vec<Rgb>,
    fade_start: Duration,
    fading: bool,
    /// `to` is a `Uniform` pattern: the next `Uniform` follows it in place instead of fading.
    uniform: bool,
    /// `to` went out as a still frame.
    still: bool,
    last_write: Option<Duration>,
    last_request: Duration,
}

impl Calibration {
    /// The first pattern: fades from `from`, what the board shows now.
    pub fn start(client: u64, from: Vec<Rgb>, to: Vec<Rgb>, uniform: bool, now: Duration) -> Self {
        let mut calibration = Self {
            client,
            shown: from.clone(),
            from,
            to: Vec::new(),
            fade_start: now,
            fading: false,
            uniform,
            still: false,
            last_write: None,
            last_request: now,
        };
        calibration.begin_fade(to, uniform, now);
        calibration
    }

    /// Another `ShowCalibration` from the owner. A slider move (`Uniform` after `Uniform`) changes the colours
    /// in place, a new pattern fades from what the board shows.
    pub fn show(&mut self, to: Vec<Rgb>, uniform: bool, now: Duration) {
        self.last_request = now;
        if to == self.to {
            return;
        }
        if uniform && self.uniform {
            self.to = to;
            if !self.fading {
                self.still = false;
            }
        } else {
            self.begin_fade(to, uniform, now);
        }
    }

    fn begin_fade(&mut self, to: Vec<Rgb>, uniform: bool, now: Duration) {
        self.from = self.shown.clone();
        self.to = to;
        self.uniform = uniform;
        self.fade_start = now;
        self.fading = self.from != self.to;
        self.still = false;
    }

    /// The frame on the board now: for a rescan that reset it.
    pub fn shown(&self) -> &[Rgb] {
        &self.shown
    }

    /// When the next frame is due (engine clock), `None` once the pattern is settled. A fade runs at `fade_gap`
    /// between frames, slider updates at 30 a second.
    pub fn due(&self, fade_gap: Duration) -> Option<Duration> {
        let after = |gap: Duration| self.last_write.map_or(Duration::ZERO, |t| t + gap);
        if self.fading {
            Some(after(fade_gap))
        } else if !self.still {
            Some(after(interval(SLIDER_FPS)))
        } else {
            None
        }
    }

    /// The frame to write at `now`, and whether it is a still one (the end of a fade, or a slider update: a
    /// frame that stays). `None` when a fade step equals what the board shows. Call when [`Self::due`] has passed.
    pub fn step(&mut self, now: Duration) -> Option<(Vec<Rgb>, bool)> {
        if self.fading {
            let t = now.saturating_sub(self.fade_start);
            if t < FADE {
                self.last_write = Some(now);
                let frame = lerp(&self.from, &self.to, t.as_secs_f32() / FADE.as_secs_f32());
                if frame == self.shown {
                    return None;
                }
                self.shown.clone_from(&frame);
                return Some((frame, false));
            }
            self.fading = false;
            self.still = false;
        }
        if self.still {
            return None;
        }
        self.still = true;
        self.last_write = Some(now);
        self.shown.clone_from(&self.to);
        Some((self.to.clone(), true))
    }

    /// When the idle time runs out (engine clock): it counts from the last request.
    pub fn deadline(&self, idle: Duration) -> Duration {
        self.last_request + idle
    }
}

/// Shortest time between two frames of a fade: 60 fps, or what the device takes.
fn fade_gap(live: &Live) -> Duration {
    interval(REACTIVE_FPS.min(u32::from(live.info.caps.max_fps).max(1)))
}

/// Ends a calibration (if one runs) and puts the board back: the active profile with the stored correction.
pub(super) fn end_calibration(slots: &mut [Slot], devices: &mut [Device], idx: usize) {
    let Some(live) = devices[idx].live.as_mut() else {
        return;
    };
    if live.calibration.take().is_some() {
        restore_board(slots, devices, idx);
    }
}

impl Engine {
    /// `ShowCalibration`: the first call starts the override, later calls change the pattern.
    pub(super) fn show_calibration(
        &mut self,
        client: &Client,
        device: &DeviceId,
        pattern: CalibrationPattern,
        plain: &[KeyId],
    ) -> Response {
        if let Err(e) = pattern.validate().and_then(|()| check_plain(plain)) {
            return Response::Error(e.to_string());
        }
        let idx = match self.live_index(device) {
            Ok(idx) => idx,
            Err(message) => return Response::Error(message),
        };
        let now = self.now();
        let dev = &mut self.devices[idx];
        if !dev.connected() {
            return Response::Error(format!("{} is not connected", dev.name));
        }
        if let Some(message) = dev.lights_refusal() {
            return Response::Error(message.into());
        }
        let live = dev.live.as_mut().expect("checked by live_index");
        if live.check.is_some() {
            return Response::Error(CAL_CHECK_RUNNING.into());
        }
        if live
            .calibration
            .as_ref()
            .is_some_and(|c| c.client != client.id)
        {
            return Response::Error(CAL_OTHER_WINDOW.into());
        }
        let blocks = cal_blocks(&live.layout);
        if !cal_blocks_usable(&blocks) {
            return Response::Error(CAL_NO_LETTERS.into());
        }
        let to = pattern_frame(&live.layout, &blocks, &pattern, plain);
        let uniform = matches!(pattern, CalibrationPattern::Uniform { .. });
        match &mut live.calibration {
            Some(calibration) => calibration.show(to, uniform, now),
            None => {
                let from = live
                    .frame
                    .as_ref()
                    .filter(|f| f.fits(&live.layout))
                    .map_or_else(|| vec![Rgb::BLACK; to.len()], |f| f.to_vec());
                live.calibration = Some(Calibration::start(client.id, from, to, uniform, now));
            }
        }
        match self.step_calibration(idx, now) {
            Ok(()) => Response::Ok,
            Err(message) => Response::Error(message),
        }
    }

    /// `EndCalibration`: the board shows the profile again. `Ok` also when none runs.
    pub(super) fn end_calibration_request(
        &mut self,
        client: &Client,
        device: &DeviceId,
    ) -> Response {
        let Some(idx) = self.find(device) else {
            return Response::Error(unknown(device));
        };
        let owner = self.devices[idx]
            .live
            .as_ref()
            .and_then(|l| l.calibration.as_ref())
            .map(|c| c.client);
        match owner {
            Some(owner) if owner != client.id => Response::Error(CAL_OTHER_WINDOW.into()),
            Some(_) => {
                end_calibration(&mut self.slots, &mut self.devices, idx);
                Response::Ok
            }
            None => Response::Ok,
        }
    }

    /// Writes the next frame of `idx`'s calibration when its time has come. A board that went away ends it; any
    /// other write error ends it too and the board is handed back, since a pattern that cannot be kept up to date
    /// is worse than none.
    fn step_calibration(&mut self, idx: usize, now: Duration) -> Result<(), String> {
        let Device {
            id, status, live, ..
        } = &mut self.devices[idx];
        let Some(live) = live else { return Ok(()) };
        let gap = fade_gap(live);
        let Some(calibration) = live.calibration.as_mut() else {
            return Ok(());
        };
        if calibration.due(gap).is_none_or(|due| due > now) {
            return Ok(());
        }
        let Some((frame, still)) = calibration.step(now) else {
            return Ok(());
        };
        let Some(provider) = self.slots[live.slot].provider() else {
            return Err("the vendor SDK is not loaded".into());
        };
        match write(provider, id, status, &live.layout, &frame, still) {
            Ok(false) => Ok(()),
            // Nothing to restore on a board that is gone: the frame goes out on replug.
            Ok(true) => {
                live.calibration = None;
                Ok(())
            }
            Err(e) => {
                live.calibration = None;
                restore_board(&mut self.slots, &mut self.devices, idx);
                Err(e)
            }
        }
    }

    /// When a fade or a slider update next needs a frame. `None` while every pattern is settled.
    pub(super) fn next_calibration_frame(&self) -> Option<Instant> {
        self.devices
            .iter()
            .filter_map(|d| {
                let live = d.live.as_ref()?;
                let due = live.calibration.as_ref()?.due(fade_gap(live))?;
                Some(self.epoch + due)
            })
            .min()
    }

    /// When the first running calibration times out.
    pub(super) fn next_calibration_deadline(&self) -> Option<Instant> {
        self.devices
            .iter()
            .filter_map(|d| {
                let calibration = d.live.as_ref()?.calibration.as_ref()?;
                Some(self.epoch + calibration.deadline(self.calibration_idle))
            })
            .min()
    }

    /// Ends the calibrations that timed out and writes the frames that are due.
    pub(super) fn run_calibrations(&mut self) {
        let now = self.now();
        for idx in 0..self.devices.len() {
            let Some(calibration) = self.devices[idx]
                .live
                .as_ref()
                .and_then(|l| l.calibration.as_ref())
            else {
                continue;
            };
            if now >= calibration.deadline(self.calibration_idle) {
                log::info!("{}: calibration timed out", self.devices[idx].id);
                end_calibration(&mut self.slots, &mut self.devices, idx);
            } else if let Err(e) = self.step_calibration(idx, now) {
                log::warn!(
                    "{}: cannot write a calibration frame: {e}",
                    self.devices[idx].id
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::fake::qwerty_layout;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    const BLACK: Rgb = Rgb::BLACK;
    const GAP: Duration = Duration::from_micros(16_666);

    fn solid(color: Rgb) -> Vec<Rgb> {
        vec![color; 4]
    }

    /// Writes every frame as soon as it is due until nothing is, like the engine's timer does. Returns each
    /// frame with the time it was written at and whether it was still.
    fn run(c: &mut Calibration, mut now: Duration) -> Vec<(Duration, Vec<Rgb>, bool)> {
        let mut out = Vec::new();
        while let Some(due) = c.due(GAP) {
            now = now.max(due);
            if let Some((frame, still)) = c.step(now) {
                out.push((now, frame, still));
            }
            assert!(out.len() < 100, "a fade must end");
        }
        out
    }

    #[test]
    fn a_new_pattern_fades_in_280_ms_and_ends_on_a_still_frame_without_a_timer() {
        let from = solid(BLACK);
        let to = solid(Rgb::new(160, 100, 40));
        let mut c = Calibration::start(1, from.clone(), to.clone(), false, ms(1000));
        assert_eq!(
            c.due(GAP),
            Some(Duration::ZERO),
            "the first frame is due now"
        );

        let frames = run(&mut c, ms(1000));
        let (last_time, last, still) = frames.last().unwrap();
        assert!(
            *still && *last == to,
            "the fade ends on the target as a still frame"
        );
        assert!(*last_time >= ms(1000) + FADE);
        assert!(
            frames[..frames.len() - 1]
                .iter()
                .all(|(_, _, still)| !still),
            "only the last frame is still"
        );
        // Frames come at the 60 fps rule and the brightness only rises.
        for pair in frames.windows(2) {
            assert!(pair[1].0 >= pair[0].0 + GAP, "{pair:?}");
            assert!(pair[1].1[0].r >= pair[0].1[0].r);
        }
        assert!((14..=19).contains(&frames.len()), "{} frames", frames.len());
        assert_eq!(c.due(GAP), None, "settled: no timer");
        assert_eq!(c.shown(), to.as_slice());
    }

    #[test]
    fn the_first_frame_of_a_fade_is_what_the_board_showed() {
        let from = solid(Rgb::new(200, 0, 0));
        let mut c = Calibration::start(1, from.clone(), solid(BLACK), false, ms(0));
        // Equal to what the board shows: nothing to write, the fade goes on.
        assert_eq!(c.step(ms(0)), None);
        assert!(c.due(GAP).is_some());
        let (frame, still) = c.step(ms(140)).unwrap();
        assert!(!still);
        assert_eq!(frame[0].r, 100, "half way");
    }

    #[test]
    fn a_pattern_equal_to_the_board_is_written_once_as_still() {
        let same = solid(Rgb::new(9, 9, 9));
        let mut c = Calibration::start(1, same.clone(), same.clone(), false, ms(0));
        let frames = run(&mut c, ms(0));
        assert_eq!(frames.len(), 1);
        assert!(frames[0].2 && frames[0].1 == same);
    }

    #[test]
    fn a_new_pattern_during_a_fade_fades_from_what_the_board_shows() {
        let mut c = Calibration::start(1, solid(BLACK), solid(Rgb::new(200, 0, 0)), false, ms(0));
        c.step(ms(0));
        let (half, _) = c.step(ms(140)).unwrap();
        assert_eq!(half[0].r, 100);
        c.show(solid(Rgb::new(0, 0, 200)), false, ms(141));
        let (next, still) = c.step(ms(141) + GAP).unwrap();
        assert!(!still);
        assert!(
            next[0].r > 90 && next[0].b < 20,
            "starts from the red half, not from black or red: {next:?}"
        );
        let frames = run(&mut c, ms(141) + GAP);
        assert_eq!(frames.last().unwrap().1, solid(Rgb::new(0, 0, 200)));
    }

    #[test]
    fn sliders_follow_in_place_at_30_frames_a_second_without_going_dark() {
        let white = |g: u8| solid(Rgb::new(160, g, g));
        let mut c = Calibration::start(1, white(100), white(100), true, ms(0));
        run(&mut c, ms(0));
        assert_eq!(c.due(GAP), None);

        // A drag: a request every 5 ms, 200 of them.
        let mut writes: Vec<(Duration, Vec<Rgb>, bool)> = Vec::new();
        for i in 0..200u64 {
            let now = ms(1000 + i * 5);
            c.show(white(100 + (i as u8 / 4)), true, now);
            while c.due(GAP).is_some_and(|due| due <= now) {
                let Some((frame, still)) = c.step(now) else {
                    break;
                };
                writes.push((now, frame, still));
            }
        }
        assert!(writes.len() > 20, "the sliders move the board");
        let seconds = 1.0;
        assert!(
            writes.len() as f32 <= 30.0 * seconds + 1.0,
            "{} frames in 1 s",
            writes.len()
        );
        for pair in writes.windows(2) {
            assert!(pair[1].0 - pair[0].0 >= interval(30) - ms(1), "{pair:?}");
        }
        assert!(
            writes.iter().all(|(_, f, still)| *still && f[0].r == 160),
            "no fade, no flash"
        );
        // The last request is shown in the end.
        let end = run(&mut c, ms(2000));
        assert_eq!(c.shown(), white(100 + 49).as_slice(), "{end:?}");
        assert_eq!(c.due(GAP), None);
    }

    #[test]
    fn a_uniform_after_a_grid_fades_and_the_next_uniform_follows_the_fade() {
        let mut c = Calibration::start(
            1,
            solid(BLACK),
            solid(Rgb::new(160, 160, 160)),
            false,
            ms(0),
        );
        run(&mut c, ms(0));
        c.show(solid(Rgb::new(160, 100, 100)), true, ms(1000));
        c.step(ms(1100)).unwrap();
        assert!(c.fading);
        c.show(solid(Rgb::new(160, 90, 90)), true, ms(1100));
        assert_eq!(
            c.from,
            solid(Rgb::new(160, 160, 160)),
            "the fade is not restarted"
        );
        let frames = run(&mut c, ms(1100));
        assert_eq!(frames.last().unwrap().1, solid(Rgb::new(160, 90, 90)));
        assert!(frames.last().unwrap().2);
    }

    #[test]
    fn it_expires_ten_minutes_after_the_last_request() {
        let mut c = Calibration::start(1, solid(BLACK), solid(Rgb::WHITE), false, ms(5));
        assert_eq!(c.deadline(IDLE), ms(5) + IDLE);
        c.show(solid(Rgb::new(1, 2, 3)), false, ms(60_000));
        assert!(c.deadline(IDLE) > ms(5) + IDLE, "a request keeps it alive");
        assert_eq!(c.deadline(IDLE), ms(60_000) + IDLE);
        // Frames are not requests.
        run(&mut c, ms(60_000));
        assert_eq!(c.deadline(IDLE), ms(60_000) + IDLE);
    }

    #[test]
    fn the_frame_lights_the_blocks_and_nothing_else() {
        let layout = qwerty_layout();
        let blocks = cal_blocks(&layout);
        assert!(cal_blocks_usable(&blocks));
        let pattern = CalibrationPattern::Grid {
            center: [0.0, 0.0],
            step: 0.4,
        };
        let colors = pattern.colors();
        let frame = pattern_frame(&layout, &blocks, &pattern, &[]);
        assert_eq!(frame.len(), layout.keys.len());
        for (cell, keys) in blocks.iter().enumerate() {
            for &key in keys {
                assert_eq!(frame[layout.index_of(key).unwrap()], colors[cell], "{key}");
            }
        }
        let lit = frame.iter().filter(|c| **c != BLACK).count();
        assert_eq!(lit, blocks.iter().map(Vec::len).sum::<usize>());
        assert_eq!(frame[layout.index_of(KeyId::Space).unwrap()], BLACK);
        assert_eq!(frame[layout.index_of(KeyId::Tab).unwrap()], BLACK);
    }

    #[test]
    fn keys_left_out_show_plain_white_beside_the_blocks_and_the_result() {
        let layout = Layout::from_json(include_str!(
            "../../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
        ))
        .unwrap();
        let blocks = cal_blocks(&layout);
        let plain_white = Rgb::new(160, 160, 160);
        // Keys this layout lacks are ignored.
        let plain = [KeyId::Space, KeyId::Escape, KeyId::KeyQ, KeyId::Numpad5];
        let is_bar = |key: KeyId| key == KeyId::Space || key.is_space_led();
        assert_eq!(layout.keys.iter().filter(|k| is_bar(k.id)).count(), 4);

        let result = CalibrationPattern::Uniform { uv: [0.3, 0.3] };
        let corrected = result.colors()[0];
        assert_ne!(corrected, plain_white);
        let frame = pattern_frame(&layout, &blocks, &result, &plain);
        for (key, color) in layout.keys.iter().zip(&frame) {
            let left_out = is_bar(key.id) || plain.contains(&key.id);
            let want = if left_out { plain_white } else { corrected };
            assert_eq!(*color, want, "{}", key.id);
        }

        // In a round the space bar is there to compare with, and every candidate stays.
        let round = CalibrationPattern::Grid {
            center: [0.3, 0.3],
            step: 0.4,
        };
        let frame = pattern_frame(&layout, &blocks, &round, &plain);
        for (key, color) in layout.keys.iter().zip(&frame) {
            let want = match blocks.iter().position(|b| b.contains(&key.id)) {
                Some(cell) => round.colors()[cell],
                None if is_bar(key.id) || key.id == KeyId::Escape => plain_white,
                None => BLACK,
            };
            assert_eq!(*color, want, "{}", key.id);
        }
    }
}
