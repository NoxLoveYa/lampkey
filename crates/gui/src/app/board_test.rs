//! The keyboard test: the daemon lights a board nobody here owns and asks what the user sees, this shows its steps and
//! helps to send the report (`core::board_test`). What each page says and asks is in `board_test/words.rs`.

use std::{collections::BTreeSet, path::Path, rc::Rc};

use led_core::{
    DeviceId, EffectKind, EffectSpec, KeyId, Layer, Layout, Rgb,
    board_test::{BoardTestState, KeyAsk, TestAnswer, TestReport, TestStatus, TestStep},
    ipc::Request,
};
use slint::{ModelRc, SharedString, VecModel};

use super::{
    App, Tag,
    area::on,
    stage::{Source, StageView},
};
use crate::{KeyboardPage, KeyboardUi, Screen, devices, geometry, keymap, sample};

mod words;

/// What the area remembers of the test.
#[derive(Default)]
pub(crate) struct TestState {
    running: Option<Running>,
    /// New boards whose test was opened or offered already: that happens once, until they are unplugged.
    offered: BTreeSet<DeviceId>,
}

struct Running {
    device: DeviceId,
    /// Its name: the board itself is gone from the list while it is unplugged.
    name: String,
    /// It was tested before.
    again: bool,
    /// The screen the test was opened from.
    home: Screen,
    layout: Option<Rc<Layout>>,
    shown: Shown,
    /// An answer is on its way: the next one waits for the reply.
    awaiting: bool,
    stopping: bool,
    copied: bool,
}

#[derive(Clone)]
enum Shown {
    /// The introduction, before the daemon has begun.
    Opening,
    Step {
        step: TestStep,
        step_no: u8,
        steps: u8,
        seq: u32,
    },
    Done(Box<TestReport>),
}

impl Running {
    fn step(&self) -> Option<&TestStep> {
        match &self.shown {
            Shown::Step { step, .. } => Some(step),
            _ => None,
        }
    }

    fn report(&self) -> Option<&TestReport> {
        match &self.shown {
            Shown::Done(report) => Some(report),
            _ => None,
        }
    }
}

fn texts<'a>(rows: impl IntoIterator<Item = &'a str>) -> ModelRc<SharedString> {
    let rows: Vec<SharedString> = rows.into_iter().map(Into::into).collect();
    ModelRc::new(VecModel::from(rows))
}

impl App {
    pub(super) fn wire_test(&self, ui: &KeyboardUi<'_>) {
        on!(self, ui, on_test_begin, |a| a.test_answer(TestAnswer::Yes));
        on!(self, ui, on_test_not_now, |a| a.test_not_now());
        on!(self, ui, on_test_stop, |a| a.test_answer(TestAnswer::Stop));
        on!(self, ui, on_test_answered, |a, i| a.test_answered(i));
        on!(self, ui, on_test_key, |a, text| a.test_key_text(&text));
        on!(self, ui, on_report_copy, |a| a.copy_report());
        on!(self, ui, on_report_show_file, |a| a.show_report_file());
        on!(self, ui, on_report_on_github, |a| a.report_on_github());
        on!(self, ui, on_report_leave, |a| a.leave_report());
    }

    fn with_test<R>(&self, f: impl FnOnce(&mut Running) -> R) -> Option<R> {
        self.state.borrow_mut().test.running.as_mut().map(f)
    }

    // ---- How it starts ----

    /// Opens the test of a board that was never tested, by itself. Someone who is busy is asked first.
    pub(super) fn offer_test(&self) {
        let (entry, free) = {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let is_new = |d: &&_| devices::can_test(d) && d.test == Some(TestStatus::New);
            let new: Vec<_> = s.devices.iter().filter(is_new).collect();
            s.test.offered.retain(|id| new.iter().any(|d| &d.id == id));
            if s.test.running.is_some() {
                return;
            }
            let Some(entry) = new.iter().find(|d| !s.test.offered.contains(&d.id)) else {
                return;
            };
            s.test.offered.insert(entry.id.clone());
            let at_rest = match s.screen {
                Screen::Lighting => true,
                Screen::Keyboard => s.keyboard.page == KeyboardPage::Setup,
                _ => false,
            };
            ((*entry).clone(), at_rest && !s.shell.veiled)
        };
        if free {
            self.start_test(&entry.id);
        } else {
            let text = format!("{} is new to led-setter. Help test its lights?", entry.name);
            let device = entry.id;
            self.toast_with(&text, "Test it", move |a| a.start_test(&device));
        }
    }

    /// Shows the first page of the test of `device`, from any screen.
    pub(crate) fn start_test(&self, device: &DeviceId) {
        let Some(entry) = self.entry(device).filter(devices::can_test) else {
            return;
        };
        self.end_tasks();
        // A calibration or a page of single keys still waiting for its layout would open over the test.
        self.with_ctl(|c| {
            c.cal_waiting = None;
            c.keys_waiting = None;
        });
        {
            let mut s = self.state.borrow_mut();
            let home = s.screen;
            s.test.offered.insert(device.clone());
            s.test.running = Some(Running {
                device: device.clone(),
                name: entry.name,
                again: matches!(entry.test, Some(TestStatus::Passed | TestStatus::Failed)),
                home,
                layout: None,
                shown: Shown::Opening,
                awaiting: true,
                stopping: false,
                copied: false,
            });
        }
        self.sync_test();
        self.open_task(KeyboardPage::Test, device);
        self.refresh_stage();
        self.send(
            Request::StartBoardTest {
                device: device.clone(),
            },
            Tag::TestStart(device.clone()),
        );
        self.send(
            Request::GetLayout {
                device: device.clone(),
                layout_id: None,
            },
            Tag::TestLayout(device.clone()),
        );
    }

    pub(crate) fn test_layout(&self, device: &DeviceId, layout: Layout) {
        // The test asks for physical keys: the space bar is one key, lit as a whole.
        let layout = Rc::new(geometry::whole_keys(&layout));
        self.with_test(|t| {
            if &t.device == device {
                t.layout = Some(layout);
            }
        });
        self.refresh_stage();
    }

    // ---- What the daemon says ----

    /// The reply to a request of the test.
    pub(crate) fn test_replied(&self, device: &DeviceId, state: BoardTestState) {
        self.with_test(|t| {
            if &t.device == device {
                t.awaiting = false;
            }
        });
        self.test_moved(device, state);
    }

    /// A step that came by itself. Before the first reply it belongs to a test that is over.
    pub(crate) fn test_event(&self, device: &DeviceId, state: BoardTestState) {
        let begun = self.with_test(|t| !matches!(t.shown, Shown::Opening));
        if begun == Some(true) {
            self.test_moved(device, state);
        }
    }

    fn test_moved(&self, device: &DeviceId, state: BoardTestState) {
        let news = self.with_test(|t| {
            if &t.device != device || t.report().is_some() {
                return false;
            }
            match state {
                BoardTestState::Step {
                    step,
                    step_no,
                    steps,
                    seq,
                } => {
                    // Replies and events come by two ways: one that was overtaken is old news.
                    if matches!(&t.shown, Shown::Step { seq: shown, .. } if seq < *shown) {
                        return false;
                    }
                    t.shown = Shown::Step {
                        step,
                        step_no,
                        steps,
                        seq,
                    };
                }
                BoardTestState::Done(report) => t.shown = Shown::Done(report),
            }
            true
        });
        if news != Some(true) {
            return;
        }
        self.sync_test();
        if self.with_test(|t| t.report().is_some()) == Some(true) {
            self.set_page(KeyboardPage::Report);
        }
        self.refresh_stage();
    }

    /// The daemon refused to begin.
    pub(crate) fn test_not_started(&self) {
        let home = self.with_test(|t| t.home);
        self.state.borrow_mut().test.running = None;
        if let Some(home) = home {
            self.go_home(home);
        }
    }

    /// The daemon refused an answer. True when the user should know.
    pub(crate) fn test_answer_refused(&self) -> bool {
        let stopping = self.with_test(|t| {
            t.awaiting = false;
            (t.report().is_none()).then_some(t.stopping)
        });
        match stopping.flatten() {
            // It was over already: the report is on show.
            None => return false,
            // No report will come, and nobody is kept here.
            Some(true) => self.test_not_now(),
            Some(false) => {}
        }
        true
    }

    // ---- What the user answers ----

    fn test_answer(&self, answer: TestAnswer) {
        let device = self.with_test(|t| {
            let stop = answer == TestAnswer::Stop;
            // "Stop here" waits for no other answer.
            if t.step().is_none() || t.stopping || (t.awaiting && !stop) {
                return None;
            }
            t.awaiting = true;
            t.stopping = stop;
            Some(t.device.clone())
        });
        if let Some(device) = device.flatten() {
            self.send(
                Request::BoardTestAnswer {
                    device: device.clone(),
                    answer,
                },
                Tag::TestAnswer(device),
            );
        }
    }

    /// Button `i` of the question on show.
    fn test_answered(&self, i: i32) {
        let answer = self.with_test(|t| {
            let answers = words::answers(t.step()?);
            Some(answers.get(usize::try_from(i).ok()?)?.1)
        });
        if let Some(answer) = answer.flatten() {
            self.test_answer(answer);
        }
    }

    /// The user pressed `key` while a key is lit: every key is an answer, also Esc and Tab.
    pub(super) fn test_key(&self, key: KeyId) {
        let asked = self.with_test(|t| {
            matches!(
                t.step(),
                Some(TestStep::Key {
                    ask: KeyAsk::Press,
                    ..
                })
            )
        });
        if asked == Some(true) {
            self.test_answer(TestAnswer::Pressed(key));
        }
    }

    /// A key press the window reported with its physical position. A key we have no id for is no answer.
    pub fn test_physical_key(&self, key: Option<KeyId>) {
        let mut listens = false;
        self.with_keyboard_ui(|ui| listens = ui.get_test_listens());
        if let Some(key) = key.filter(|_| listens) {
            self.test_key(key);
        }
    }

    /// The same as Slint text: the fallback when the physical hook isn't installed.
    fn test_key_text(&self, text: &str) {
        if self.state.borrow().physical_keys {
            return;
        }
        if let Some(key) = keymap::from_text(text) {
            self.test_key(key);
        }
    }

    // ---- How it ends ----

    /// "Not now", or a test that cannot go on: back to where the user was.
    fn test_not_now(&self) {
        let home = self.with_test(|t| t.home);
        self.end_test();
        if let Some(home) = home {
            self.go_home(home);
            if home != Screen::Keyboard {
                self.say_where_the_test_is();
            }
        }
    }

    fn say_where_the_test_is(&self) {
        self.toast("The test is in the keyboard setup when you want it.");
    }

    fn go_home(&self, home: Screen) {
        self.set_page(KeyboardPage::Setup);
        self.go(home);
    }

    /// Ends the test, if there is one, and gives the board back. True when it was still running.
    fn end_test(&self) -> bool {
        let Some(test) = self.state.borrow_mut().test.running.take() else {
            return false;
        };
        let running = test.report().is_none();
        if running {
            self.send(
                Request::PutOffBoardTest {
                    device: test.device,
                },
                Tag::TestEnd,
            );
        }
        running
    }

    /// Something else leads away from the test.
    pub(super) fn close_test(&self) {
        if self.end_test() {
            self.say_where_the_test_is();
        }
    }

    /// Esc on a page of the test. It leaves the first and the last one; in between it is too easily pressed, and
    /// "Stop here" is the way out.
    pub(super) fn test_escape(&self) {
        match self.with_test(|t| (t.report().is_some(), t.step().cloned())) {
            Some((true, _)) => self.leave_report(),
            Some((false, None | Some(TestStep::Intro))) => self.test_not_now(),
            _ => {}
        }
    }

    /// From the report on to the app: a board that works to choosing its look.
    fn leave_report(&self) {
        let left = self.with_test(|t| {
            let works = t.report().is_some_and(|r| words::works(r.outcome));
            (t.device.clone(), works, t.home)
        });
        let Some((device, works, home)) = left else {
            return;
        };
        self.end_test();
        if works {
            self.select_device(&device);
            self.go_home(Screen::Lighting);
        } else {
            self.go_home(home);
        }
    }

    // ---- Sending the report ----

    fn report(&self) -> Option<TestReport> {
        self.with_test(|t| t.report().cloned()).flatten()
    }

    fn copy_report(&self) {
        let Some(report) = self.report() else { return };
        let copied = self.host.copy_text(&report.text);
        self.with_test(|t| t.copied = copied.is_ok());
        self.sync_test();
        match copied {
            Ok(()) => self.dismiss_error(),
            Err(e) => {
                log::warn!("cannot copy the report: {e}");
                self.show_error(
                    "Couldn't copy the report. Click in its text, then press Ctrl+A and Ctrl+C.",
                );
            }
        }
    }

    fn show_report_file(&self) {
        let Some(file) = self.report().and_then(|r| r.file) else {
            return;
        };
        if let Err(e) = self.host.show_file(Path::new(&file)) {
            log::warn!("cannot show the report: {e}");
            self.show_error("Couldn't show the file. Copy the report instead.");
        }
    }

    fn report_on_github(&self) {
        let Some(report) = self.report() else { return };
        if let Err(e) = self.host.open_url(&words::issue_url(&report)) {
            log::warn!("cannot open the browser: {e}");
            self.show_error("Couldn't open the browser. Copy the report instead.");
        }
    }

    // ---- What is on show ----

    /// The board as the real one should be lit now, except where that would give the answer away.
    pub(super) fn test_stage(&self) -> StageView {
        let s = self.state.borrow();
        let test = s.test.running.as_ref();
        let step = test.and_then(Running::step);
        let layout = test
            .and_then(|t| t.layout.clone())
            .unwrap_or_else(|| Rc::new(sample::ansi_61()));
        let all = |c: Rgb| vec![c; layout.keys.len()];
        let mut selected = Vec::new();
        let (colors, name) = match step {
            Some(TestStep::Moving | TestStep::Typing) => {
                return StageView {
                    source: Source::Layers {
                        layout,
                        layers: vec![Layer::new(EffectSpec::default_for(EffectKind::Wave))],
                    },
                    name: "Keyboard with moving colours".into(),
                    ..StageView::default()
                };
            }
            Some(
                TestStep::Solid { color }
                | TestStep::Holding { color, .. }
                | TestStep::Steady { color },
            ) => (
                all(*color),
                format!("Keyboard, all keys {}", words::color(*color)),
            ),
            // The picture of a key to press stays dark: it would tell the user which one to press, and a wrong key map
            // would go unnoticed.
            Some(TestStep::Key {
                ask: KeyAsk::Press, ..
            }) => (Vec::new(), "Keyboard, dark on purpose".into()),
            Some(TestStep::Key { key, .. }) => {
                selected.push(*key);
                let lit = |k: KeyId| if k == *key { Rgb::WHITE } else { Rgb::BLACK };
                (
                    layout.keys.iter().map(|k| lit(k.id)).collect(),
                    "Keyboard with the lit key".into(),
                )
            }
            _ => (Vec::new(), "Keyboard, not lit".into()),
        };
        StageView {
            source: Source::Colors { layout, colors },
            selected,
            name,
            ..StageView::default()
        }
    }

    /// Writes the page of the test, or the report.
    fn sync_test(&self) {
        let s = self.state.borrow();
        let Some(test) = s.test.running.as_ref() else {
            return;
        };
        self.with_keyboard_ui(|ui| match &test.shown {
            Shown::Done(report) => {
                let page = words::result(report);
                ui.set_report_title(page.title.into());
                ui.set_report_sub(page.sub.into());
                ui.set_report_findings(texts(report.findings.iter().map(String::as_str)));
                ui.set_report_text(report.text.as_str().into());
                ui.set_report_has_file(report.file.is_some());
                ui.set_report_copied(test.copied);
                ui.set_report_next(page.next.into());
            }
            shown => {
                let intro = TestStep::Intro;
                let (step, step_no, steps) = match shown {
                    Shown::Step {
                        step,
                        step_no,
                        steps,
                        ..
                    } => (step, *step_no, *steps),
                    _ => (&intro, 0, 0),
                };
                let page = words::page(step, &test.name, test.again);
                ui.set_test_phase(page.phase);
                ui.set_test_ready(test.step().is_some());
                ui.set_test_title(page.title.into());
                ui.set_test_sub(page.sub.into());
                ui.set_test_line(page.line.into());
                ui.set_test_answers(texts(words::answers(step).iter().map(|a| a.0)));
                ui.set_test_step(step_no.into());
                ui.set_test_steps(steps.into());
                match step {
                    TestStep::Key { n, of, .. } => {
                        ui.set_test_part(f32::from(n.saturating_sub(1)) / f32::from(*of.max(&1)));
                        ui.set_test_part_text(format!("Key {n} of {of}").into());
                    }
                    TestStep::Holding { seconds, .. } => {
                        ui.set_test_seconds((*seconds).into());
                        ui.set_test_left((*seconds).into());
                    }
                    _ => {}
                }
                ui.set_test_turn(ui.get_test_turn().wrapping_add(1));
            }
        });
    }
}
