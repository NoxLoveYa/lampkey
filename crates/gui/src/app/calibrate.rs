//! The calibration on the UI thread, "Make white look white" (`docs/SWITCHES.md` §5, §6): it asks for the layout, finds
//! the nine blocks of keys on it, shows each step on the keyboard (`ShowCalibration`), paces the wheel and the sliders,
//! lets keys be left out of the correction, and on Save writes the user's switch file and sets both on the board. The
//! steps themselves are `crate::switches::calibrate::Flow`; this file puts them on screen and talks to the daemon. The
//! stage never shows a candidate colour: its keys are grey, the keyboard is the instrument.

use std::{
    collections::BTreeSet,
    rc::Rc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use led_core::{
    DeviceId, KeyId, Layout, Rgb,
    device::{DeviceEntry, DeviceStatus},
    ipc::{CAL_CHECK_RUNNING, CAL_NO_LETTERS, CAL_OTHER_WINDOW, Request},
    switches::{
        CELLS, MAX_TEXT, SwitchFile, SwitchSetting, U_MAX, V_MAX, cal_blocks, cal_blocks_usable,
        from_uv, slugify,
    },
};
use slint::{ModelRc, Timer, TimerMode, VecModel};

use super::{
    App, Tag,
    stage::{Source, StageInput, StageView, to_color},
    switches::keys::{choose, group_keys, show_box},
    sync_model,
};
use crate::{
    CalCell, CalPhase, KeyboardPage, Switches, geometry, sample,
    selection::Selection,
    switches::{
        assign::{self, NONE_ID},
        calibrate::{
            Flow, Pacer, Phase, SLIDER_PAGE, SLIDER_STEP, Save, cell_letter, cell_words, date_text,
            default_name, signed,
        },
        wheel,
    },
};

/// A key that is lit on the keyboard, drawn neutral grey: the screen cannot show what the housing does.
const LIT: Rgb = Rgb::new(0x8f, 0x8b, 0x86);
/// A key left out of the correction, lit plain white on the keyboard.
const PLAIN: Rgb = Rgb::new(0xff, 0xfc, 0xf7);
const LOST: &str = "Keyboard disconnected. Your lighting is unchanged.";
const LAYOUT_CHANGED: &str = "The keyboard's layout changed. Your lighting is unchanged.";
const NO_DRIVER: &str = "The keyboard's driver is gone. Install it again to calibrate.";
/// What the daemon says when it refuses (`Response::Error`), shown as it is.
const DAEMON_WORDS: [&str; 3] = [CAL_CHECK_RUNNING, CAL_OTHER_WINDOW, CAL_NO_LETTERS];

/// The models of the screen, kept for its whole life.
#[derive(Clone, Default)]
pub(super) struct Models {
    cells: Rc<VecModel<CalCell>>,
}

impl Models {
    pub(super) fn attach(&self, sw: &Switches<'_>) {
        sw.set_cal_cells(ModelRc::from(self.cells.clone()));
        // The sliders' range and steps are the flow's, not numbers of the .slint file.
        sw.set_cal_u_limit(U_MAX);
        sw.set_cal_v_limit(V_MAX);
        sw.set_cal_step(SLIDER_STEP);
        sw.set_cal_page(SLIDER_PAGE);
        sw.set_cal_wheel_step(wheel::STEP);
        sw.set_cal_wheel_page(wheel::PAGE);
        sw.on_cal_wheel_picture(wheel::picture);
    }
}

/// The calibration while it is on show.
pub(super) struct Cal {
    device: DeviceId,
    layout_id: String,
    /// The keyboard as the rounds draw it: no legends but the letter of each block.
    lettered: Rc<Layout>,
    /// The same with its legends, for the fine step. The space bar is one key.
    board: Rc<Layout>,
    blocks: [Vec<KeyId>; CELLS],
    flow: Flow,
    /// The keys left out of the correction. They are saved with it, so leaving changes nothing.
    out: Selection,
    /// The stage chooses the keys of `out`.
    choosing: bool,
    pointer: (f32, f32),
    /// What the board had at the start: Undo goes back to it.
    before: Option<SwitchSetting>,
    /// `ShowCalibration` has been accepted: the daemon holds an override that `EndCalibration` ends. Never set while
    /// another window holds it, so this window cannot end that one's.
    started: bool,
    /// The daemon (or the unplugged board) has ended the override already.
    lost: bool,
    error: Option<String>,
    pacer: Pacer,
    /// Fires the last slider value when the 30 per second gap has passed.
    timer: Timer,
}

/// What the screen shows now.
struct View {
    phase: CalPhase,
    round: i32,
    progress: String,
    pace: &'static str,
    cells: Vec<CalCell>,
    can_back: bool,
    can_next: bool,
    last: bool,
    can_widen: bool,
    choosing: bool,
    /// The keys left out, by name; empty for none.
    out: String,
    /// There is a space bar, and it is left out.
    bar: bool,
    bar_out: bool,
    title: String,
    sub: String,
    error: String,
}

/// What the wheel and the two sliders show: one colour.
struct Tone {
    uv: [f32; 2],
    at: [f32; 2],
    start: [f32; 2],
    color: slint::Color,
    words: String,
    share: String,
}

impl Tone {
    fn of(flow: &Flow) -> Option<Self> {
        let uv = flow.uv()?;
        let gains = from_uv(uv);
        let [r, g, b] = gains.map(|gain| (gain * 255.0).round() as u8);
        let (words, share) = wheel::words(gains);
        Some(Self {
            uv,
            at: flow.on_wheel()?,
            start: flow.start_on_wheel()?,
            color: to_color(Rgb::new(r, g, b)),
            words,
            share,
        })
    }

    fn show(self, s: &Switches<'_>) {
        s.set_cal_u(self.uv[0]);
        s.set_cal_v(self.uv[1]);
        s.set_cal_u_text(signed(self.uv[0]).into());
        s.set_cal_v_text(signed(self.uv[1]).into());
        s.set_cal_wheel_x(self.at[0]);
        s.set_cal_wheel_y(self.at[1]);
        s.set_cal_start_x(self.start[0]);
        s.set_cal_start_y(self.start[1]);
        s.set_cal_colour(self.color);
        s.set_cal_colour_words(self.words.into());
        s.set_cal_colour_share(self.share.into());
    }
}

/// `layout` with no legends but the letters A to I on the middle key of each block.
fn with_letters(layout: &Layout, blocks: &[Vec<KeyId>; CELLS]) -> Layout {
    let mut lettered = layout.clone();
    for key in &mut lettered.keys {
        key.label = String::new();
    }
    for (i, block) in blocks.iter().enumerate() {
        let middle = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let spots: Vec<_> = lettered
            .keys
            .iter()
            .enumerate()
            .filter(|(_, k)| block.contains(&k.id))
            .map(|(at, k)| (at, middle(k.rect)))
            .collect();
        let n = spots.len() as f32;
        let x = spots.iter().map(|(_, m)| m.0).sum::<f32>() / n;
        let y = spots.iter().map(|(_, m)| m.1).sum::<f32>() / n;
        let far = |m: (f32, f32)| (m.0 - x).hypot(m.1 - y);
        if let Some((at, _)) = spots.iter().min_by(|a, b| far(a.1).total_cmp(&far(b.1))) {
            lettered.keys[*at].label = cell_letter(i).to_string();
        }
    }
    lettered
}

impl Cal {
    fn switch_name(&self) -> Option<&str> {
        self.before
            .as_ref()
            .filter(|s| s.id != NONE_ID)
            .map(|s| s.name.as_str())
    }

    /// The keys left out that this keyboard has.
    fn out_here(&self) -> Vec<KeyId> {
        let here = |key: &&KeyId| self.board.key(**key).is_some();
        self.out.keys().iter().filter(here).copied().collect()
    }

    /// What to do in the result step: the keys left out are the white to reach.
    fn title(&self) -> &'static str {
        match self.out_here().as_slice() {
            _ if self.choosing => "Leave keys out",
            [] => "Fine-tune",
            [KeyId::Space] => "Match the space bar",
            [_] => "Match the plain white key",
            _ => "Match the plain white keys",
        }
    }

    /// What to look at.
    fn sub(&self, fine: bool) -> String {
        let out = self.out_here();
        let bar = out == [KeyId::Space];
        if self.choosing {
            return "Click keys on the picture, or drag a box over them.".into();
        }
        if !fine {
            let seen = out
                .iter()
                .any(|k| !self.blocks.iter().any(|b| b.contains(k)));
            let plain = match (seen, bar) {
                (false, _) => "",
                (_, true) => " The space bar is plain white.",
                _ => " Keys left out are plain white.",
            };
            return format!("Look at your keyboard, not the screen.{plain}");
        }
        let what = if out.is_empty() {
            "Every key shows the result. "
        } else {
            ""
        };
        format!("{what}Watch your keyboard, not the screen.")
    }

    fn view(&self) -> View {
        let fine = self.flow.phase() == Phase::Fine;
        let cells = (0..CELLS)
            .map(|i| CalCell {
                letter: cell_letter(i).to_string().into(),
                words: cell_words(i).into(),
                picked: self.flow.pick() == Some(i),
                focus: self.flow.focus() == i,
            })
            .collect();
        let failed = self.error.is_some();
        View {
            phase: if failed {
                CalPhase::Error
            } else if fine {
                CalPhase::Fine
            } else {
                CalPhase::Grid
            },
            round: i32::from(self.flow.round_number()),
            progress: self.flow.progress_text(),
            pace: self.flow.pace_text(),
            cells,
            can_back: self.flow.can_back(),
            can_next: self.flow.can_next(),
            last: self.flow.picks_last(),
            can_widen: self.flow.can_widen(),
            choosing: self.choosing && fine && !failed,
            out: group_keys(&self.board, &self.out_here()),
            bar: self.board.key(KeyId::Space).is_some(),
            bar_out: self.out.keys().contains(&KeyId::Space),
            title: self.title().into(),
            sub: self.sub(fine),
            error: self.error.clone().unwrap_or_default(),
        }
    }
}

fn today() -> String {
    date_text(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
}

/// `text` cut to `MAX_TEXT` characters.
fn cut(text: &str) -> String {
    text.chars().take(MAX_TEXT).collect()
}

impl App {
    pub(super) fn wire_calibration(&self, sw: &Switches<'_>) {
        let weak = self.me.clone();
        macro_rules! on {
            ($register:ident, |$a:ident $(, $arg:ident)*| $body:expr) => {{
                let weak = weak.clone();
                sw.$register(move |$($arg),*| {
                    if let Some($a) = weak.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_cal_choose, |a, i| a.cal_choose(i as usize));
        on!(on_cal_move, |a, dx, dy| a.cal_move(dx, dy));
        on!(on_cal_next, |a| a.cal_next());
        on!(on_cal_back, |a| a.cal_back());
        on!(on_cal_widen, |a| a.cal_widen());
        on!(on_cal_by_hand, |a| a.cal_by_hand());
        on!(on_cal_slide, |a, axis, v| a.cal_slide(axis as usize, v));
        on!(on_cal_nudge, |a, axis, by| a.cal_nudge(axis as usize, by));
        on!(on_cal_turn, |a, x, y| a
            .cal_slider_step(|f| f.turn_to([x, y]).is_some()));
        on!(on_cal_turn_by, |a, x, y| a
            .cal_slider_step(|f| f.turn_by([x, y]).is_some()));
        on!(on_cal_reset, |a| a.cal_reset());
        on!(on_cal_choose_keys, |a| a.cal_choose_keys());
        on!(on_cal_keys_done, |a| {
            a.cal_choosing_done();
        });
        on!(on_cal_keys_space, |a| a.cal_change_out(|cal| {
            cal.out.toggle(KeyId::Space);
            true
        }));
        on!(on_cal_keys_none, |a| a.cal_change_out(|cal| {
            cal.out.clear();
            true
        }));
        on!(on_cal_name_edited, |a, text| a.cal_text_edited(true, &text));
        on!(on_cal_author_edited, |a, text| a
            .cal_text_edited(false, &text));
        on!(on_cal_export, |a| a.cal_export());
        on!(on_cal_save, |a| a.cal_save());
    }

    // ---- opening ----

    /// "Make white look white": the layout first, then the screen opens on it.
    pub(crate) fn start_calibration(&self, device: &DeviceId) {
        let Some(entry) = self.entry(device) else {
            return;
        };
        let busy = self
            .with_ctl(|c| c.cal.is_some() || c.cal_waiting.is_some())
            .unwrap_or(true);
        if busy || entry.status == DeviceStatus::Disconnected {
            return;
        }
        self.with_ctl(|c| c.cal_waiting = Some(device.clone()));
        self.send(
            Request::GetLayout {
                device: device.clone(),
                layout_id: None,
            },
            Tag::CalLayout(device.clone()),
        );
    }

    pub(crate) fn cal_layout_arrived(&self, device: &DeviceId, layout: Layout) {
        let wanted = self
            .with_ctl(|c| c.cal_waiting.take_if(|w| w == device))
            .flatten();
        let (Some(_), Some(entry)) = (wanted, self.entry(device)) else {
            return;
        };
        let blocks = cal_blocks(&layout);
        if !cal_blocks_usable(&blocks) {
            self.cal_error_only(&entry, CAL_NO_LETTERS);
            return;
        }
        let before = entry.switch.as_deref().cloned();
        let name = default_name(
            before
                .as_ref()
                .filter(|s| s.id != NONE_ID)
                .map(|s| s.name.as_str()),
        );
        let author = self.with_ctl(|c| c.store.author()).unwrap_or_default();
        let board = geometry::whole_keys(&layout);
        let mut out = Selection::default();
        for key in before.as_ref().map(assign::left_out).unwrap_or_default() {
            out.toggle(key);
        }
        let cal = Cal {
            device: device.clone(),
            layout_id: layout.id,
            lettered: Rc::new(with_letters(&board, &blocks)),
            board: Rc::new(board),
            blocks,
            out,
            choosing: false,
            pointer: (0.0, 0.0),
            flow: Flow::new(Flow::start_of(before.as_ref())),
            before,
            started: false,
            lost: false,
            error: None,
            pacer: Pacer::default(),
            timer: Timer::default(),
        };
        self.with_ctl(|c| c.cal = Some(cal));
        self.with_switches(|s| {
            s.set_cal_name(name.into());
            s.set_cal_author(author.into());
        });
        self.cal_refresh();
        self.open_task(KeyboardPage::Calibrate, device);
        self.cal_show();
    }

    /// The screen with nothing to calibrate: the reason and the way back.
    fn cal_error_only(&self, entry: &DeviceEntry, text: &str) {
        let dark = Rc::new(sample::ansi_60(false));
        let cal = Cal {
            device: entry.id.clone(),
            layout_id: dark.id.clone(),
            lettered: dark.clone(),
            board: dark,
            blocks: Default::default(),
            out: Selection::default(),
            choosing: false,
            pointer: (0.0, 0.0),
            flow: Flow::new([0.0, 0.0]),
            before: entry.switch.as_deref().cloned(),
            started: false,
            lost: true,
            error: Some(text.to_owned()),
            pacer: Pacer::default(),
            timer: Timer::default(),
        };
        self.with_ctl(|c| c.cal = Some(cal));
        self.cal_refresh();
        self.open_task(KeyboardPage::Calibrate, &entry.id);
    }

    // ---- what is on the keyboard ----

    /// Shows the flow's pattern on the keyboard now (a round, Back, Reset): the first call starts the override.
    fn cal_show(&self) {
        self.with_ctl(|c| {
            if let Some(cal) = c.cal.as_mut() {
                cal.pacer.reset();
                cal.timer.stop();
            }
        });
        self.cal_send_latest();
    }

    /// The colour or the keys left out changed: sent at once when 30 per second allows, else the timer sends the last.
    fn cal_paced(&self) {
        let now = self.host.monotonic_ms();
        let wait = self
            .with_ctl(|c| {
                let cal = c.cal.as_mut().filter(|cal| cal.error.is_none())?;
                cal.pacer.changed(now)
            })
            .flatten();
        match wait {
            Some(0) => self.cal_send_latest(),
            Some(ms) => self.cal_arm(ms),
            None => {}
        }
    }

    fn cal_arm(&self, ms: u64) {
        let weak = self.me.clone();
        self.with_ctl(|c| {
            if let Some(cal) = c.cal.as_mut() {
                cal.timer.start(
                    TimerMode::SingleShot,
                    Duration::from_millis(ms),
                    move || {
                        if let Some(app) = weak.upgrade() {
                            app.cal_tick();
                        }
                    },
                );
            }
        });
    }

    fn cal_tick(&self) {
        let now = self.host.monotonic_ms();
        let state = self
            .with_ctl(|c| {
                let cal = c.cal.as_mut()?;
                Some((cal.pacer.due(now), cal.pacer.wait(now)))
            })
            .flatten();
        match state {
            Some((true, _)) => self.cal_send_latest(),
            Some((false, wait)) if wait > 0 => self.cal_arm(wait),
            _ => {}
        }
    }

    fn cal_send_latest(&self) {
        let sent = self.with_ctl(|c| {
            let cal = c.cal.as_mut().filter(|cal| cal.error.is_none())?;
            cal.started = true;
            let plain = cal.out.keys().iter().copied().collect();
            Some((cal.device.clone(), cal.flow.pattern(), plain))
        });
        if let Some(Some((device, pattern, plain))) = sent {
            self.send(
                Request::ShowCalibration {
                    device: device.clone(),
                    pattern,
                    plain,
                },
                Tag::CalShow(device),
            );
        }
    }

    // ---- the screen ----

    fn cal_refresh(&self) {
        let Some((models, view, tone)) = self
            .with_ctl(|c| {
                let cal = c.cal.as_ref()?;
                self.with_keyboard_ui(|ui| show_box(ui, &cal.out, cal.pointer));
                Some((c.cal_models.clone(), cal.view(), Tone::of(&cal.flow)))
            })
            .flatten()
        else {
            return;
        };
        sync_model(&models.cells, view.cells);
        self.with_switches(|s| {
            s.set_cal_phase(view.phase);
            s.set_cal_round(view.round);
            s.set_cal_progress(view.progress.into());
            s.set_cal_pace(view.pace.into());
            s.set_cal_can_back(view.can_back);
            s.set_cal_can_next(view.can_next);
            s.set_cal_last(view.last);
            s.set_cal_can_widen(view.can_widen);
            if let Some(tone) = tone {
                tone.show(s);
            }
            s.set_cal_choosing(view.choosing);
            s.set_cal_out(view.out.into());
            s.set_cal_bar(view.bar);
            s.set_cal_bar_out(view.bar_out);
            s.set_cal_fine_title(view.title.into());
            s.set_cal_sub(view.sub.into());
            s.set_cal_error(view.error.into());
        });
        self.refresh_stage();
    }

    /// The blocks in grey with their letters, or the whole keyboard in the fine step; the keys left out in white.
    pub(super) fn cal_stage(&self) -> StageView {
        let guard = self.switches.borrow();
        let Some(cal) = guard.as_ref().and_then(|c| c.cal.as_ref()) else {
            return StageView::default();
        };
        let failed = cal.error.is_some();
        let fine = cal.flow.phase() == Phase::Fine;
        let layout = if fine || failed {
            cal.board.clone()
        } else {
            cal.lettered.clone()
        };
        let lit = |id| !failed && (fine || cal.blocks.iter().any(|b| b.contains(&id)));
        let block = |id| cal.blocks.iter().any(|b| b.contains(&id));
        // In a round a block shows its candidate, left out or not.
        let plain = |id| !failed && cal.out.keys().contains(&id) && (fine || !block(id));
        let colors = layout
            .keys
            .iter()
            .map(|k| match k.id {
                id if plain(id) => PLAIN,
                id if lit(id) => LIT,
                _ => Rgb::BLACK,
            })
            .collect();
        let choosing = cal.choosing && fine && !failed;
        let picked = cal.flow.pick().filter(|_| !fine && !failed);
        let selected = match picked {
            Some(i) => cal.blocks[i].clone(),
            None if choosing => cal.out_here(),
            None => Vec::new(),
        };
        StageView {
            source: Source::Colors { layout, colors },
            selected,
            interactive: choosing || !fine && !failed,
            name: match (failed, fine) {
                (true, _) => "Keyboard, not lit by the calibration".into(),
                _ if choosing => "Keyboard, choose the keys to leave out".into(),
                (_, true) => "Keyboard, every key shows the result".into(),
                _ => "Keyboard with the blocks A to I".into(),
            },
            ..StageView::default()
        }
    }

    /// A click on a block picks it. While keys are chosen to be left out it chooses them.
    pub(super) fn cal_input(&self, input: StageInput) {
        let choosing =
            |c: &mut super::switches::SwitchCtl| c.cal.as_ref().is_some_and(|c| c.choosing);
        if self.with_ctl(choosing) == Some(true) {
            self.cal_change_out(|cal| choose(&mut cal.out, &mut cal.pointer, &cal.board, input));
            return;
        }
        let key = match input {
            StageInput::Down { key: Some(key), .. } | StageInput::Act(key) => key,
            _ => return,
        };
        let block = self
            .with_ctl(|c| c.cal.as_ref()?.blocks.iter().position(|b| b.contains(&key)))
            .flatten();
        if let Some(block) = block {
            self.cal_choose(block);
        }
    }

    /// Runs `f` on the flow; a pattern it returns goes to the keyboard. The screen follows.
    fn cal_step(&self, f: impl FnOnce(&mut Flow) -> bool) -> bool {
        let changed = self
            .with_ctl(|c| {
                c.cal
                    .as_mut()
                    .filter(|cal| cal.error.is_none())
                    .is_some_and(|cal| f(&mut cal.flow))
            })
            .unwrap_or(false);
        if changed {
            self.cal_refresh();
        }
        changed
    }

    pub(crate) fn cal_choose(&self, cell: usize) {
        self.cal_step(|f| f.choose(cell));
    }

    pub(crate) fn cal_move(&self, dx: i32, dy: i32) {
        self.cal_step(|f| {
            f.move_focus(dx, dy);
            true
        });
    }

    pub(crate) fn cal_next(&self) {
        if self.cal_step(|f| f.next().is_some()) {
            self.cal_show();
        }
    }

    pub(crate) fn cal_back(&self) {
        if self.cal_step(|f| f.back().is_some()) {
            self.cal_show();
        }
    }

    pub(crate) fn cal_widen(&self) {
        if self.cal_step(|f| f.widen().is_some()) {
            self.toast("Nine other blocks are lit now");
            self.cal_show();
        }
    }

    pub(crate) fn cal_by_hand(&self) {
        if self.cal_step(|f| {
            f.by_hand();
            true
        }) {
            self.cal_show();
        }
    }

    pub(crate) fn cal_reset(&self) {
        if self.cal_step(|f| f.reset().is_some()) {
            self.cal_show();
        }
    }

    /// An event of the wheel or a slider: only these follow (not the stage or the blocks), and a frame goes out only
    /// when the point changed.
    fn cal_slider_step(&self, f: impl FnOnce(&mut Flow) -> bool) {
        let moved = self
            .with_ctl(|c| {
                let cal = c.cal.as_mut().filter(|cal| cal.error.is_none())?;
                f(&mut cal.flow).then(|| Tone::of(&cal.flow))?
            })
            .flatten();
        let Some(tone) = moved else {
            return;
        };
        self.with_switches(|s| tone.show(s));
        self.cal_paced();
    }

    pub(crate) fn cal_slide(&self, axis: usize, value: f32) {
        self.cal_slider_step(|f| f.slide(axis, value).is_some());
    }

    pub(crate) fn cal_nudge(&self, axis: usize, by: f32) {
        self.cal_slider_step(|f| f.nudge(axis, by).is_some());
    }

    // ---- the keys left out ----

    fn cal_choose_keys(&self) {
        self.with_ctl(|c| {
            if let Some(cal) = c.cal.as_mut() {
                cal.choosing = cal.flow.phase() == Phase::Fine;
            }
        });
        self.cal_refresh();
    }

    /// The stage no longer chooses keys. False when it did not.
    pub(super) fn cal_choosing_done(&self) -> bool {
        let ended = self.with_ctl(|c| {
            let cal = c.cal.as_mut();
            let cal = cal.filter(|cal| cal.choosing && cal.error.is_none())?;
            cal.choosing = false;
            cal.out.end_drag();
            Some(())
        });
        let ended = ended.flatten().is_some();
        if ended {
            self.cal_refresh();
        }
        ended
    }

    /// Runs `f` on the keys left out. When it says something changed, the screen shows it, and the keyboard too when
    /// the keys are others.
    fn cal_change_out(&self, f: impl FnOnce(&mut Cal) -> bool) {
        let (seen, other) = self
            .with_ctl(|c| {
                let cal = c.cal.as_mut().filter(|cal| cal.error.is_none())?;
                let before = cal.out.keys().clone();
                Some((f(cal), before != *cal.out.keys()))
            })
            .flatten()
            .unwrap_or_default();
        if seen {
            self.cal_refresh();
        }
        if other {
            self.cal_paced();
        }
    }

    /// Name and Author are limited to what a switch file holds; the field is cut as the text arrives.
    pub(crate) fn cal_text_edited(&self, name: bool, text: &str) {
        let cut = cut(text);
        if cut != text {
            self.with_switches(|s| {
                if name {
                    s.set_cal_name(cut.into());
                } else {
                    s.set_cal_author(cut.into());
                }
            });
        }
    }

    // ---- leaving ----

    /// Ends the calibration, saved or not: the keyboard goes back to its lighting.
    pub(super) fn cal_close(&self) {
        let cal = self.with_ctl(|c| {
            c.cal_waiting = None;
            c.cal.take()
        });
        if let Some(Some(cal)) = cal
            && cal.started
            && !cal.lost
        {
            self.send(
                Request::EndCalibration {
                    device: cal.device.clone(),
                },
                Tag::CalEnd(cal.device),
            );
        }
        if self.page() == KeyboardPage::Calibrate {
            self.set_page(KeyboardPage::Setup);
        }
    }

    /// The daemon's words as the screen says them: its own refusals as they are, anything else with a lead-in.
    fn refusal_text(message: &str) -> String {
        if DAEMON_WORDS.contains(&message) {
            message.to_owned()
        } else {
            format!("Couldn't show the test colours: {message}")
        }
    }

    /// The daemon refused the layout the screen waited for: it opens with the reason, but only while this
    /// window still waits for that device (a reply after leaving, or for another device, opens nothing).
    pub(crate) fn cal_layout_refused(&self, device: &DeviceId, message: &str) {
        let waited = self
            .with_ctl(|c| c.cal_waiting.take_if(|w| w == device))
            .flatten();
        if let (Some(_), Some(entry)) = (waited, self.entry(device)) {
            self.cal_error_only(&entry, &Self::refusal_text(message));
        }
    }

    /// The daemon refused a pattern: its words become the error on screen and the override is not
    /// ours. A refusal that arrives after the end (or for another device) changes nothing.
    pub(crate) fn cal_show_refused(&self, device: &DeviceId, message: &str) {
        let text = Self::refusal_text(message);
        let hit = self
            .with_ctl(|c| {
                c.cal
                    .as_mut()
                    .filter(|cal| &cal.device == device)
                    .map(|cal| {
                        cal.started = false;
                        cal.error = Some(text);
                        cal.timer.stop();
                    })
            })
            .flatten();
        if hit.is_some() {
            self.cal_refresh();
        }
    }

    /// The keyboard went away or changed layout: the daemon has ended the override itself.
    pub(super) fn cal_device_changed(&self, entry: &DeviceEntry) {
        let lost = match entry.status {
            DeviceStatus::Disconnected | DeviceStatus::Error(_) => Some(LOST),
            // It has no layout then either, but the layout is not what changed.
            DeviceStatus::SdkMissing => Some(NO_DRIVER),
            _ => None,
        };
        if let Some(text) = lost {
            self.cal_lost(&entry.id, text);
            return;
        }
        let layout_id = entry.layout.as_ref().map(|l| l.id.as_str());
        let changed = self
            .with_ctl(|c| {
                c.cal
                    .as_ref()
                    .filter(|cal| cal.device == entry.id && cal.error.is_none())
                    .is_some_and(|cal| layout_id != Some(cal.layout_id.as_str()))
            })
            .unwrap_or(false);
        if changed {
            self.cal_lost(&entry.id, LAYOUT_CHANGED);
        }
    }

    pub(super) fn cal_device_removed(&self, id: &DeviceId) {
        self.cal_lost(id, LOST);
    }

    fn cal_lost(&self, device: &DeviceId, text: &str) {
        let hit = self
            .with_ctl(|c| {
                c.cal
                    .as_mut()
                    .filter(|cal| &cal.device == device && cal.error.is_none())
                    .map(|cal| {
                        cal.lost = true;
                        cal.started = false;
                        cal.error = Some(text.to_owned());
                        cal.timer.stop();
                    })
            })
            .flatten();
        if hit.is_some() {
            self.cal_refresh();
        }
    }

    // ---- the result ----

    /// The switch file of the result, with the texts of the fields. `None` outside the result step.
    fn cal_file(&self) -> Option<(SwitchFile, String)> {
        let (name, author) = self.with_switches(|s| (s.get_cal_name(), s.get_cal_author()))?;
        let guard = self.switches.borrow();
        let ctl = guard.as_ref()?;
        let cal = ctl.cal.as_ref().filter(|cal| cal.error.is_none())?;
        let name = name.trim();
        let name = if name.is_empty() {
            default_name(cal.switch_name())
        } else {
            name.to_owned()
        };
        let known = cal.before.as_ref().and_then(|s| ctl.lists.find(&s.id));
        let date = today();
        let file = cal.flow.file(&Save {
            name: &name,
            author: author.trim(),
            maker: known.map_or("Yours", |e| e.maker.as_str()),
            housing: known.map_or("", |e| e.housing.as_str()),
            board: &cal.layout_id,
            date: &date,
        })?;
        Some((file, author.trim().to_owned()))
    }

    /// Save: Yours gets the file, the board gets the switch, the override ends, a toast offers Undo.
    pub(crate) fn cal_save(&self) {
        let Some((file, author)) = self.cal_file() else {
            return;
        };
        let kept = |cal: &Cal| -> (DeviceId, Option<SwitchSetting>, BTreeSet<KeyId>) {
            (
                cal.device.clone(),
                cal.before.clone(),
                cal.out.keys().clone(),
            )
        };
        let Some((device, before, out)) = self.with_ctl(|c| c.cal.as_ref().map(kept)).flatten()
        else {
            return;
        };
        let saved = self.with_ctl(|c| {
            let saved = c.store.save(file);
            if saved.is_ok() {
                c.store.set_author(&author);
            }
            c.refresh_yours();
            saved
        });
        let entry = match saved {
            Some(Ok(entry)) => entry,
            Some(Err(e)) => {
                self.toast(&format!("Couldn't save the switch: {e}"));
                return;
            }
            None => return,
        };
        self.set_board_switch(&device, Some(&entry), Some(&out));
        let device_name = self.entry(&device).map_or_else(String::new, |e| e.name);
        self.cal_close();
        self.sync_device_rows();
        self.toast_undo_switch(
            device.clone(),
            &format!("Saved. {device_name} now uses {}.", entry.name),
            move |app| app.undo_switch(device, before),
        );
    }

    /// Export: the same file, anywhere. The screen stays.
    pub(crate) fn cal_export(&self) {
        let Some((mut file, _)) = self.cal_file() else {
            return;
        };
        let slug = slugify(&file.name);
        file.id = format!("yours/{slug}");
        let Some(path) = self.host.pick_save(&format!("{slug}.json")) else {
            return;
        };
        let written = file.to_json().map_err(|e| e.to_string()).and_then(|json| {
            catalog::write_atomic(&path, json.as_bytes()).map_err(|e| e.to_string())
        });
        match written {
            Ok(()) => {
                let shown = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                self.toast(&format!("Exported to {shown}"));
            }
            Err(e) => self.toast(&format!("Couldn't export the switch: {e}")),
        }
    }

    /// "Undo" on the toast: the board's setting from before the save is back; the file stays.
    pub(super) fn undo_switch(&self, device: DeviceId, switch: Option<SwitchSetting>) {
        self.send_switch(device, switch);
        self.toast("Undone. The previous setting is back.");
    }
}
