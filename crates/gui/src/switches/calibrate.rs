//! The flow of the calibration (`docs/SWITCHES.md` §5, §6), without a window: the rounds of the 3 x 3 search with
//! Back and "None look white", the wheel and the sliders of the result step, the pacing of the frames they send, and
//! the switch file a save writes. `app/calibrate.rs` puts it on screen and sends the patterns to the daemon.

use led_core::switches::{
    CELLS, Calibration, CalibrationPattern, How, MAX_TEXT, ROUNDS, Round, SWITCH_SCHEMA,
    SwitchFile, SwitchSetting, U_MAX, V_MAX, from_uv, to_uv,
};

use super::wheel;

/// The result step's slider step, and the larger step of PgUp / PgDn. The dialog reads them from the window.
pub const SLIDER_STEP: f32 = 0.05;
pub const SLIDER_PAGE: f32 = 0.2;

/// A slider value on the 0.05 grid.
fn snap(x: f32) -> f32 {
    (x / SLIDER_STEP).round() * SLIDER_STEP
}
/// Frames the sliders send per second at most (§5.2).
pub const MAX_SENDS_PER_SECOND: u64 = 30;
const SEND_GAP_MS: u64 = 1000 / MAX_SENDS_PER_SECOND + 1;

/// One round on screen and the cell picked in it.
#[derive(Debug, Clone, Copy)]
struct Step {
    round: Round,
    pick: Option<usize>,
}

/// The result step: the point that the wheel and the sliders both show, and where "Reset" goes back to.
#[derive(Debug, Clone, Copy)]
struct Fine {
    uv: [f32; 2],
    origin: [f32; 2],
    how: How,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// A round of nine candidates.
    Grid,
    /// The sliders.
    Fine,
}

/// Where the search is. The first step is round 1 at the board's current switch.
#[derive(Debug, Clone)]
pub struct Flow {
    /// Where the search started: the board's current switch as `(u, v)`. Round 1 may begin nearer, it reaches less.
    start: [f32; 2],
    steps: Vec<Step>,
    fine: Option<Fine>,
    /// The cell the arrow keys stand on (roving focus), E at first.
    focus: usize,
}

impl Flow {
    pub fn new(start: [f32; 2]) -> Self {
        let round = Round::start(start);
        Self {
            start: to_uv(from_uv(start)),
            steps: vec![Step { round, pick: None }],
            fine: None,
            focus: 4,
        }
    }

    /// The start point for a board whose switch is `current`: its gains as `(u, v)`, `(0, 0)` without one.
    pub fn start_of(current: Option<&SwitchSetting>) -> [f32; 2] {
        current.map_or([0.0, 0.0], |s| to_uv(s.gains))
    }

    pub fn phase(&self) -> Phase {
        if self.fine.is_some() {
            Phase::Fine
        } else {
            Phase::Grid
        }
    }

    fn step(&self) -> &Step {
        self.steps.last().expect("a flow always has a round")
    }

    fn step_mut(&mut self) -> &mut Step {
        self.steps.last_mut().expect("a flow always has a round")
    }

    /// 1 to 3 for the pips; the result step shows all three.
    pub fn round_number(&self) -> u8 {
        match self.phase() {
            Phase::Grid => self.step().round.number(),
            Phase::Fine => ROUNDS,
        }
    }

    /// "Round 2 of 3", "Result after 3 rounds", "Adjusting by hand".
    pub fn progress_text(&self) -> String {
        match (&self.fine, self.round_number()) {
            (Some(f), _) if f.how == How::EyeManual => "Adjusting by hand".into(),
            (Some(_), n) => format!("Result after {n} rounds"),
            (None, n) => format!("Round {n} of {ROUNDS}"),
        }
    }

    /// How far apart the blocks of this round are.
    pub fn pace_text(&self) -> &'static str {
        ["Big steps", "Smaller steps", "Fine steps"][usize::from(self.round_number()) - 1]
    }

    /// What the board shows now: the round's nine candidates, or one white.
    pub fn pattern(&self) -> CalibrationPattern {
        match &self.fine {
            Some(f) => CalibrationPattern::Uniform { uv: f.uv },
            None => {
                let r = self.step().round;
                CalibrationPattern::Grid {
                    center: r.center,
                    step: r.step,
                }
            }
        }
    }

    // ---- the grid ----

    pub fn pick(&self) -> Option<usize> {
        self.step().pick
    }

    pub fn focus(&self) -> usize {
        self.focus
    }

    /// Picks `cell` (A = 0 to I = 8) and moves the focus there. `false` when it is out of range or not a round.
    pub fn choose(&mut self, cell: usize) -> bool {
        if cell >= CELLS || self.fine.is_some() {
            return false;
        }
        self.step_mut().pick = Some(cell);
        self.focus = cell;
        true
    }

    /// Arrow keys: the focus (and with it the pick, as in a radio group) moves one cell, no wrap.
    pub fn move_focus(&mut self, dx: i32, dy: i32) {
        let (col, row) = ((self.focus % 3) as i32 + dx, (self.focus / 3) as i32 + dy);
        if (0..3).contains(&col) && (0..3).contains(&row) {
            self.choose((row * 3 + col) as usize);
        }
    }

    /// The third pick ends the search: the button says "Next: fine-tune".
    pub fn picks_last(&self) -> bool {
        self.fine.is_none() && self.step().round.pick(0).is_some_and(|next| next.is_done())
    }

    pub fn can_next(&self) -> bool {
        self.fine.is_none() && self.step().pick.is_some()
    }

    pub fn can_back(&self) -> bool {
        self.fine.is_some() || self.steps.len() > 1
    }

    /// "None look white": round 1 again with the wide step, once.
    pub fn can_widen(&self) -> bool {
        self.fine.is_none() && self.steps.len() == 1 && self.step().round.wider().is_some()
    }

    /// Next. The pattern to show, `None` when there is no pick.
    pub fn next(&mut self) -> Option<CalibrationPattern> {
        let step = *self.step();
        let next = step.round.pick(step.pick?)?;
        if next.is_done() {
            // The same colour, within what the sliders reach: nothing jumps later.
            let uv = to_uv(from_uv(next.center));
            self.fine = Some(Fine {
                uv,
                origin: uv,
                how: How::Eye3x3,
            });
        } else {
            self.steps.push(Step {
                round: next,
                pick: None,
            });
            self.focus = 4;
        }
        Some(self.pattern())
    }

    pub fn widen(&mut self) -> Option<CalibrationPattern> {
        if !self.can_widen() {
            return None;
        }
        let wide = self.step().round.wider()?;
        self.steps.push(Step {
            round: wide,
            pick: None,
        });
        self.focus = 4;
        Some(self.pattern())
    }

    /// Back: from the result to the last round (its pick kept), from a round to the one before (its pick kept).
    pub fn back(&mut self) -> Option<CalibrationPattern> {
        if self.fine.take().is_none() {
            if self.steps.len() < 2 {
                return None;
            }
            self.steps.pop();
        }
        self.focus = self.step().pick.unwrap_or(4);
        Some(self.pattern())
    }

    // ---- the result step ----

    /// "Adjust by hand": the sliders at the start point.
    pub fn by_hand(&mut self) -> CalibrationPattern {
        self.fine = Some(Fine {
            uv: self.start,
            origin: self.start,
            how: How::EyeManual,
        });
        self.pattern()
    }

    pub fn uv(&self) -> Option<[f32; 2]> {
        self.fine.map(|f| f.uv)
    }

    /// Goes to `uv`, a point the sliders reach. `None` outside the result step, and when the point does not change: no
    /// frame goes to the keyboard for a slider that stays where it is (a drag inside one step, a key at the limit).
    fn go(&mut self, uv: [f32; 2]) -> Option<CalibrationPattern> {
        let fine = self.fine.as_mut()?;
        if uv == fine.uv {
            return None;
        }
        fine.uv = uv;
        Some(self.pattern())
    }

    /// Slider `axis` (0 cool-warm, 1 green-magenta) to `value`, on the slider grid. The other one stays, so this one
    /// ends where the two together reach the strongest correction.
    pub fn slide(&mut self, axis: usize, value: f32) -> Option<CalibrationPattern> {
        let mut uv = self.uv()?;
        let axis = axis.min(1);
        let end = [U_MAX, V_MAX][axis].min(V_MAX - uv[1 - axis].abs());
        uv[axis] = snap(value).clamp(-end, end);
        self.go(uv)
    }

    /// One arrow key or page key on slider `axis`: `by` is added to its value.
    pub fn nudge(&mut self, axis: usize, by: f32) -> Option<CalibrationPattern> {
        let at = self.uv()?[axis.min(1)];
        self.slide(axis, at + by)
    }

    /// Where the handle of the wheel is: always the point the sliders show.
    pub fn on_wheel(&self) -> Option<[f32; 2]> {
        self.uv().map(|uv| wheel::place_of(from_uv(uv)))
    }

    /// Where "Reset" puts the handle.
    pub fn start_on_wheel(&self) -> Option<[f32; 2]> {
        self.fine.map(|f| wheel::place_of(from_uv(f.origin)))
    }

    /// The handle goes to a place on the wheel, or to the edge nearest to it.
    pub fn turn_to(&mut self, at: [f32; 2]) -> Option<CalibrationPattern> {
        self.go(to_uv(wheel::gains_at(at)))
    }

    /// One arrow key or page key on the wheel.
    pub fn turn_by(&mut self, by: [f32; 2]) -> Option<CalibrationPattern> {
        let [x, y] = self.on_wheel()?;
        self.turn_to([x + by[0], y + by[1]])
    }

    pub fn reset(&mut self) -> Option<CalibrationPattern> {
        let origin = self.fine?.origin;
        self.go(origin)
    }

    #[cfg(test)]
    pub fn how(&self) -> Option<How> {
        self.fine.map(|f| f.how)
    }

    /// The switch file a save writes: one calibration made on `board` (a layout id) on `date`.
    pub fn file(&self, save: &Save<'_>) -> Option<SwitchFile> {
        let fine = self.fine?;
        Some(SwitchFile {
            schema: SWITCH_SCHEMA,
            id: String::new(),
            name: save.name.trim().to_owned(),
            maker: save.maker.to_owned(),
            housing: save.housing.to_owned(),
            wootility: None,
            calibrations: vec![Calibration {
                author: save.author.trim().to_owned(),
                gains: from_uv(fine.uv),
                how: fine.how,
                instrument: None,
                board: save.board.to_owned(),
                date: save.date.to_owned(),
            }],
        })
    }
}

/// The texts of a save.
pub struct Save<'a> {
    pub name: &'a str,
    pub author: &'a str,
    pub maker: &'a str,
    pub housing: &'a str,
    pub board: &'a str,
    pub date: &'a str,
}

/// The name a calibrated switch starts with: "Magnetic Jade (calibrated)", cut to fit. Calibrating a calibrated
/// switch again keeps one suffix.
pub fn default_name(switch: Option<&str>) -> String {
    let suffix = " (calibrated)";
    let base = switch.map_or("My switch", str::trim);
    let base = base.strip_suffix(suffix).unwrap_or(base);
    let room = MAX_TEXT - suffix.len();
    let base: String = base.chars().take(room).collect();
    format!("{base}{suffix}")
}

/// What the blocks say besides their letter: "cooler, greener", "as it is", "warmer, pinker".
pub fn cell_words(cell: usize) -> String {
    let col = ["cooler", "", "warmer"][cell % 3];
    let row = ["greener", "", "pinker"][cell / 3];
    let words: Vec<&str> = [col, row].into_iter().filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        "as it is".into()
    } else {
        words.join(", ")
    }
}

/// `A` to `I`.
pub fn cell_letter(cell: usize) -> char {
    char::from(b'A' + cell as u8)
}

/// A slider value as the dialog shows it: `+0.20`, `−0.15`.
pub fn signed(x: f32) -> String {
    let sign = if x < -0.0005 { '−' } else { '+' };
    format!("{sign}{:.2}", x.abs())
}

/// `2026-12-21` for `secs` since the Unix epoch, in UTC.
pub fn date_text(secs: u64) -> String {
    // Days to civil date (H. Hinnant's algorithm), valid for the whole range a u64 of seconds can hold.
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Paces the frames the sliders send: at most [`MAX_SENDS_PER_SECOND`], and the last value always goes out
/// (the caller asks again at [`Pacer::wait`]). Times are milliseconds on any steady clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct Pacer {
    last_sent: Option<u64>,
    pending: bool,
}

impl Pacer {
    /// A new value arrived at `now`. `Some(0)`: send it now; `Some(ms)`: ask again in `ms` and send then.
    pub fn changed(&mut self, now: u64) -> Option<u64> {
        self.pending = true;
        match self.wait(now) {
            0 => {
                self.sent(now);
                Some(0)
            }
            ms => Some(ms),
        }
    }

    /// Milliseconds until the next frame may go out.
    pub fn wait(&self, now: u64) -> u64 {
        self.last_sent
            .map_or(0, |last| (last + SEND_GAP_MS).saturating_sub(now))
    }

    /// True when a value is waiting and the gap has passed: send the latest value.
    pub fn due(&mut self, now: u64) -> bool {
        if self.pending && self.wait(now) == 0 {
            self.sent(now);
            return true;
        }
        false
    }

    fn sent(&mut self, now: u64) {
        self.last_sent = Some(now);
        self.pending = false;
    }

    /// A frame that is not a slider frame went out (a round): the next slider frame is not held back by it.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use led_core::switches::{GAIN_MIN, STEP_WIDE};

    use super::*;

    fn grid(flow: &Flow) -> ([f32; 2], f32) {
        match flow.pattern() {
            CalibrationPattern::Grid { center, step } => (center, step),
            other => panic!("not a grid: {other:?}"),
        }
    }

    fn near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5
    }

    #[test]
    fn the_rounds_halve_the_step_and_end_in_the_result() {
        let mut flow = Flow::new([0.0, 0.0]);
        assert_eq!(grid(&flow), ([0.0, 0.0], 0.4));
        assert_eq!(
            (flow.progress_text().as_str(), flow.pace_text()),
            ("Round 1 of 3", "Big steps")
        );
        assert!(!flow.can_next() && !flow.can_back() && flow.can_widen());

        assert!(flow.choose(5)); // F: warmer
        assert!(flow.can_next());
        flow.next().unwrap();
        let (c, s) = grid(&flow);
        assert!(near(c, [0.4, 0.0]) && (s - 0.2).abs() < 1e-6);
        assert_eq!(
            (flow.progress_text().as_str(), flow.pace_text()),
            ("Round 2 of 3", "Smaller steps")
        );
        assert_eq!(flow.pick(), None, "a new round starts without a pick");
        assert_eq!(flow.focus(), 4, "and the focus on E");
        assert!(!flow.picks_last());

        flow.choose(0);
        flow.next().unwrap();
        assert_eq!(
            (flow.progress_text().as_str(), flow.pace_text()),
            ("Round 3 of 3", "Fine steps")
        );
        assert!(flow.picks_last(), "the third pick leads to the sliders");

        flow.choose(4);
        let pattern = flow.next().unwrap();
        assert_eq!(flow.phase(), Phase::Fine);
        let CalibrationPattern::Uniform { uv } = pattern else {
            panic!("{pattern:?}");
        };
        // F moved u by +0.4, A moved (u, v) by (-0.2, -0.2), E stays.
        assert!(near(uv, [0.2, -0.2]), "{uv:?}");
        assert_eq!(flow.how(), Some(How::Eye3x3));
        assert_eq!(flow.progress_text(), "Result after 3 rounds");
        assert!(!flow.can_next());
    }

    #[test]
    fn every_pattern_the_flow_makes_is_one_the_daemon_accepts() {
        let mut flow = Flow::new([1.1, -1.1]);
        flow.pattern().validate().unwrap();
        flow.widen().unwrap().validate().unwrap();
        while flow.phase() == Phase::Grid {
            flow.choose(8);
            flow.next().unwrap().validate().unwrap();
        }
        flow.nudge(1, 50.0);
        flow.pattern().validate().unwrap();
        flow.nudge(0, -50.0).unwrap().validate().unwrap();
    }

    #[test]
    fn next_without_a_pick_does_nothing() {
        let mut flow = Flow::new([0.0, 0.0]);
        assert!(flow.next().is_none());
        assert_eq!(flow.phase(), Phase::Grid);
        assert!(!flow.choose(9), "there are nine cells");
        assert_eq!(flow.pick(), None);
    }

    #[test]
    fn back_restores_the_round_and_its_pick() {
        let mut flow = Flow::new([0.0, 0.0]);
        assert!(flow.back().is_none(), "no Back in round 1");
        flow.choose(2);
        flow.next().unwrap();
        flow.choose(7);
        let back = flow.back().unwrap();
        assert!(matches!(back, CalibrationPattern::Grid { step, .. } if (step - 0.4).abs() < 1e-6));
        assert_eq!((flow.pick(), flow.focus()), (Some(2), 2));
        assert!(flow.next().is_some(), "the old pick still counts");
        // From the result Back goes to the last round, with its pick.
        flow.choose(1);
        flow.next().unwrap();
        flow.choose(3);
        flow.next().unwrap();
        assert_eq!(flow.phase(), Phase::Fine);
        flow.back().unwrap();
        assert_eq!((flow.phase(), flow.pick()), (Phase::Grid, Some(3)));
        assert_eq!(
            (flow.progress_text().as_str(), flow.pace_text()),
            ("Round 3 of 3", "Fine steps")
        );
    }

    #[test]
    fn none_look_white_widens_round_one_once_and_back_undoes_it() {
        let mut flow = Flow::new([0.2, 0.1]);
        let wide = flow.widen().unwrap();
        assert!(matches!(wide, CalibrationPattern::Grid { step, .. } if step == STEP_WIDE));
        assert_eq!(
            (flow.progress_text().as_str(), flow.pace_text()),
            ("Round 1 of 3", "Big steps")
        );
        assert!(!flow.can_widen() && flow.can_back());
        assert!(flow.widen().is_none());
        // Four picks reach the same resolution from the wide round.
        let mut picks = 0;
        while flow.phase() == Phase::Grid {
            flow.choose(4);
            flow.next().unwrap();
            picks += 1;
        }
        assert_eq!(picks, 4);
        let uv = flow.uv().unwrap();
        assert!(near(uv, [0.2, 0.1]));
        // Back to the normal round 1.
        while flow.back().is_some() {}
        assert!(
            matches!(grid(&flow), (_, step) if (step - 0.4).abs() < 1e-6),
            "{:?}",
            grid(&flow)
        );
        assert!(flow.can_widen());
    }

    #[test]
    fn arrows_move_the_pick_over_the_grid_without_wrapping() {
        let mut flow = Flow::new([0.0, 0.0]);
        assert_eq!(flow.focus(), 4);
        flow.move_focus(1, 0);
        assert_eq!((flow.focus(), flow.pick()), (5, Some(5)));
        flow.move_focus(1, 0);
        assert_eq!(flow.focus(), 5, "F is the right edge");
        flow.move_focus(0, -1);
        flow.move_focus(0, -1);
        assert_eq!(flow.focus(), 2);
        flow.move_focus(-1, 0);
        flow.move_focus(-1, 0);
        flow.move_focus(-1, 0);
        assert_eq!(flow.focus(), 0);
    }

    #[test]
    fn by_hand_starts_at_the_start_point_and_reset_goes_back_to_it() {
        let current = SwitchSetting::new("a/b", "B", from_uv([0.3, -0.2]));
        let mut flow = Flow::new(Flow::start_of(Some(&current)));
        flow.choose(8);
        flow.next().unwrap();
        let pattern = flow.by_hand();
        let CalibrationPattern::Uniform { uv } = pattern else {
            panic!("{pattern:?}");
        };
        assert!(
            (uv[0] - 0.3).abs() < 0.01 && (uv[1] + 0.2).abs() < 0.01,
            "{uv:?}"
        );
        assert_eq!(flow.how(), Some(How::EyeManual));
        assert_eq!(flow.progress_text(), "Adjusting by hand");
        let start = flow.uv().unwrap();
        flow.nudge(0, SLIDER_PAGE).unwrap();
        flow.nudge(1, -SLIDER_STEP).unwrap();
        assert_ne!(flow.uv().unwrap(), start);
        flow.reset().unwrap();
        assert_eq!(flow.uv().unwrap(), start);
        // Back from the sliders goes to the round the user left, not round 1.
        flow.back().unwrap();
        assert_eq!(flow.phase(), Phase::Grid);
        assert_eq!(
            (flow.progress_text().as_str(), flow.pace_text()),
            ("Round 2 of 3", "Smaller steps")
        );
        assert_eq!(Flow::start_of(None), [0.0, 0.0]);
    }

    #[test]
    fn reset_after_the_rounds_goes_back_to_the_result() {
        let mut flow = Flow::new([0.0, 0.0]);
        for _ in 0..3 {
            flow.choose(2);
            flow.next().unwrap();
        }
        let result = flow.uv().unwrap();
        flow.go([0.0, 0.0]);
        flow.reset().unwrap();
        assert_eq!(flow.uv().unwrap(), result);
        assert!(flow.reset().is_none(), "already at the result: no frame");
        let mut grid_only = Flow::new([0.0, 0.0]);
        assert!(
            grid_only.reset().is_none(),
            "sliders exist only in the result step"
        );
        assert!(grid_only.nudge(0, 0.05).is_none());
    }

    #[test]
    fn sliders_clamp_and_snap_to_the_step() {
        let mut flow = Flow::new([0.0, 0.0]);
        flow.by_hand();
        flow.nudge(0, 0.05).unwrap();
        flow.nudge(0, 0.05).unwrap();
        assert!((flow.uv().unwrap()[0] - 0.1).abs() < 1e-5);
        // Each stops at the strongest correction, and the other one stays where it is.
        flow.nudge(1, 10.0).unwrap();
        assert_eq!(flow.uv().unwrap(), [0.1, V_MAX - 0.1]);
        flow.nudge(1, -10.0).unwrap();
        assert_eq!(flow.uv().unwrap(), [0.1, 0.1 - V_MAX]);
        let g = from_uv(flow.uv().unwrap());
        assert!(g.iter().cloned().fold(0.0, f32::max) == 1.0);
        assert!((g.iter().cloned().fold(1.0, f32::min) - GAIN_MIN).abs() < 1e-4);
        flow.slide(1, 0.0).unwrap();
        flow.slide(0, 9.0).unwrap();
        assert_eq!(flow.uv().unwrap(), [U_MAX, 0.0]);
    }

    #[test]
    fn a_slider_moves_alone_from_a_point_between_its_steps() {
        let mut flow = Flow::new([0.123, -0.217]);
        flow.by_hand();
        let v = flow.uv().unwrap()[1];
        flow.slide(0, 0.31).unwrap();
        let uv = flow.uv().unwrap();
        assert!((uv[0] - 0.3).abs() < 1e-5);
        assert_eq!(uv[1], v);
    }

    #[test]
    fn the_wheel_and_the_sliders_show_one_colour() {
        let mut flow = Flow::new(to_uv([1.0, 0.76, 0.81]));
        assert!(flow.on_wheel().is_none(), "there is no wheel in a round");
        flow.by_hand();
        let start = flow.on_wheel().unwrap();
        assert!(near(flow.start_on_wheel().unwrap(), start));

        flow.turn_to([0.5, -0.3]).unwrap();
        assert!((flow.on_wheel().unwrap()[0] - 0.5).abs() < 2e-3);
        flow.pattern().validate().unwrap();
        // A slider moves the handle, the wheel the sliders.
        flow.slide(0, -0.5).unwrap();
        assert!(flow.on_wheel().unwrap()[0] < 0.0, "cooler is left");
        flow.turn_to([0.6, 0.0]).unwrap();
        assert!(flow.uv().unwrap()[0] > 0.3);

        // There and back with the arrows is where it was; the edge holds the handle.
        let before = flow.on_wheel().unwrap();
        for by in [[0.04, 0.0], [0.0, 0.16], [-0.04, 0.0], [0.0, -0.16]] {
            flow.turn_by(by).unwrap();
        }
        let after = flow.on_wheel().unwrap();
        assert!((after[0] - before[0]).hypot(after[1] - before[1]) < 5e-3);
        for _ in 0..40 {
            if let Some(pattern) = flow.turn_by([0.16, 0.16]) {
                pattern.validate().unwrap();
            }
        }
        let [x, y] = flow.on_wheel().unwrap();
        assert!((x.hypot(y) - 1.0).abs() < 2e-3);

        flow.turn_to([0.0, 0.0]).unwrap();
        assert_eq!(
            flow.uv().unwrap(),
            [0.0, 0.0],
            "the middle is no correction"
        );
        flow.reset().unwrap();
        assert!(near(flow.on_wheel().unwrap(), start));
    }

    #[test]
    fn a_slider_that_stays_where_it_is_makes_no_frame() {
        let mut flow = Flow::new([0.0, 0.0]);
        flow.by_hand();
        // Values inside the same step snap to the point the slider is on.
        for i in 0..20 {
            assert!(flow.slide(0, 0.001 * i as f32).is_none(), "{i}");
        }
        assert!(flow.slide(0, 0.06).is_some(), "0.06 is the 0.05 step");
        assert!(flow.slide(0, 0.06).is_none(), "the same step again");
        assert!(flow.go([SLIDER_STEP, 0.0]).is_none());
        // At the limit the keys have nowhere to go.
        flow.nudge(0, 100.0).unwrap();
        assert_eq!(flow.uv().unwrap()[0], U_MAX);
        assert!(flow.nudge(0, SLIDER_STEP).is_none());
        assert!(flow.nudge(0, SLIDER_PAGE).is_none());
        assert!(flow.nudge(0, -SLIDER_STEP).is_some());
    }

    #[test]
    fn the_file_holds_one_calibration_and_reads_back() {
        let mut flow = Flow::new([0.0, 0.0]);
        assert!(
            flow.file(&save("x")).is_none(),
            "nothing to save in a round"
        );
        flow.by_hand();
        flow.go([0.2, 0.15]);
        let file = flow
            .file(&Save {
                name: "  Magnetic Jade (calibrated) ",
                author: " Ada ",
                maker: "Gateron",
                housing: "PC top",
                board: "wooting/60he-ansi",
                date: "2026-12-21",
            })
            .unwrap();
        assert_eq!(file.name, "Magnetic Jade (calibrated)");
        assert_eq!(file.calibrations.len(), 1);
        let c = &file.calibrations[0];
        assert_eq!((c.how, c.author.as_str()), (How::EyeManual, "Ada"));
        assert_eq!(c.gains, from_uv([0.2, 0.15]));
        // The id comes from the store; with one the file validates.
        let mut with_id = file;
        with_id.id = "yours/magnetic-jade-calibrated".into();
        with_id.validate().unwrap();
    }

    fn save(name: &str) -> Save<'_> {
        Save {
            name,
            author: "",
            maker: "Yours",
            housing: "",
            board: "wooting/60he-ansi",
            date: "2026-12-21",
        }
    }

    #[test]
    fn names_and_words() {
        assert_eq!(
            default_name(Some("Magnetic Jade")),
            "Magnetic Jade (calibrated)"
        );
        assert_eq!(default_name(None), "My switch (calibrated)");
        assert_eq!(
            default_name(Some("Magnetic Jade (calibrated)")),
            "Magnetic Jade (calibrated)",
            "a second calibration does not stack the suffix"
        );
        let long = default_name(Some(&"x".repeat(100)));
        assert_eq!(long.chars().count(), MAX_TEXT);
        assert!(long.ends_with("(calibrated)"));
        let words: Vec<String> = (0..9).map(cell_words).collect();
        assert_eq!(words[0], "cooler, greener");
        assert_eq!(words[2], "warmer, greener");
        assert_eq!(words[4], "as it is");
        assert_eq!(words[7], "pinker");
        assert_eq!(words[8], "warmer, pinker");
        assert_eq!((cell_letter(0), cell_letter(8)), ('A', 'I'));
        assert_eq!(signed(0.2), "+0.20");
        assert_eq!(signed(-0.15), "−0.15");
        assert_eq!(signed(0.0), "+0.00");
    }

    #[test]
    fn dates_are_utc_calendar_days() {
        assert_eq!(date_text(0), "1970-01-01");
        assert_eq!(date_text(951_782_400), "2000-02-29");
        assert_eq!(date_text(1_766_275_200), "2025-12-21");
        assert_eq!(date_text(1_798_070_399), "2026-12-23");
        assert_eq!(date_text(1_798_070_400), "2026-12-24");
    }

    #[test]
    fn the_pacer_sends_at_most_thirty_a_second_and_never_loses_the_last_value() {
        let mut p = Pacer::default();
        assert_eq!(p.changed(1_000), Some(0), "the first frame goes at once");
        // A drag: a value every 5 ms for a second.
        let mut sent = 1;
        let mut waiting = None;
        for t in (1_005..2_000).step_by(5) {
            match p.changed(t) {
                Some(0) => sent += 1,
                Some(ms) => waiting = Some(t + ms),
                None => unreachable!(),
            }
            if let Some(at) = waiting
                && t >= at
                && p.due(t)
            {
                sent += 1;
                waiting = None;
            }
        }
        assert!(sent <= 31, "{sent} frames in a second");
        assert!(sent >= 25, "{sent}: the sliders still follow the hand");
        // The drag stopped with a value held back: it goes out once the gap has passed.
        let mut p = Pacer::default();
        p.changed(0);
        let held = p.changed(10).expect("held back");
        assert!(held > 0 && !p.due(10));
        assert!(p.due(10 + held));
        assert!(!p.due(1_000), "nothing is left to send");
        p.changed(5_000);
        p.reset();
        assert_eq!(p.changed(5_001), Some(0));
    }
}
