//! Calibration by eye (`docs/SWITCHES.md` §5): nine candidate whites on the keyboard, the user picks the one
//! that looks most like plain white, the step halves, three rounds.
//!
//! The GUI drives a [`Round`] (it keeps the earlier rounds for Back) and sends each one as a
//! [`CalibrationPattern::Grid`]; the daemon lights the blocks of [`cal_blocks`] with [`CalibrationPattern::colors`].
//! Cells are named A to I, row-major: column `i` runs cooler to warmer (`u`), row `j` runs greener to more
//! magenta (`v`).

use serde::{Deserialize, Serialize};

use crate::{color::Rgb, key::KeyId, layout::Layout};

use super::{
    SwitchError,
    gains::{Gains, U_MAX, UV_LIMIT, V_MAX, from_uv, test_white},
    setting::MAX_OVERRIDE_KEYS,
};

/// Candidates per round.
pub const CELLS: usize = 9;
/// Picks of a normal run.
pub const ROUNDS: u8 = 3;
/// Step of the first round.
pub const STEP_START: f32 = 0.4;
/// Step after "None look white": reaches ±1.2 from the centre.
pub const STEP_WIDE: f32 = 0.8;
/// The step of the last pick, so the final resolution (±0.05, ±3.5 %). A round at this step is done.
pub const STEP_MIN: f32 = 0.05;
/// Largest step the daemon accepts.
pub const STEP_MAX: f32 = 0.8;

fn clamp_uv(uv: [f32; 2]) -> [f32; 2] {
    uv.map(|x| {
        if x.is_finite() {
            x.clamp(-UV_LIMIT, UV_LIMIT)
        } else {
            0.0
        }
    })
}

/// The nine points `center + (i·step, j·step)`, `i` and `j` from −1 to 1, cells A to I (row-major: `j` is the
/// row). Each point clamps to ±[`UV_LIMIT`], so a pick is always a valid centre.
pub fn grid_candidates(center: [f32; 2], step: f32) -> [[f32; 2]; CELLS] {
    let [u, v] = clamp_uv(center);
    let step = if step.is_finite() { step } else { 0.0 };
    std::array::from_fn(|cell| {
        let (i, j) = ((cell % 3) as f32 - 1.0, (cell / 3) as f32 - 1.0);
        clamp_uv([u + i * step, v + j * step])
    })
}

/// One step of the search: where it is centred and how far apart the candidates are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Round {
    pub center: [f32; 2],
    pub step: f32,
    /// This search began with "None look white" ([`Round::wider`]), which is allowed once.
    pub wide: bool,
}

impl Round {
    /// First round, at the board's current switch (`to_uv` of its gains) or `(0, 0)`.
    pub fn start(center: [f32; 2]) -> Self {
        Self {
            center: clamp_uv(center),
            step: STEP_START,
            wide: false,
        }
    }

    pub fn candidates(&self) -> [[f32; 2]; CELLS] {
        grid_candidates(self.center, self.step)
    }

    /// The round after picking `cell` (0 = A to 8 = I): centred on it, half the step.
    /// `None` when the search is done or `cell` is out of range.
    pub fn pick(&self, cell: usize) -> Option<Round> {
        if self.is_done() || cell >= CELLS {
            return None;
        }
        Some(Round {
            center: self.candidates()[cell],
            step: self.step / 2.0,
            wide: self.wide,
        })
    }

    /// "None look white": the first round again with the wide step, once per search (the picks after it keep
    /// [`Round::wide`], so the first of them is not offered it again). `None` in any other round.
    pub fn wider(&self) -> Option<Round> {
        (self.step == STEP_START && !self.wide).then_some(Round {
            center: self.center,
            step: STEP_WIDE,
            wide: true,
        })
    }

    /// The last pick was made: `center` is the result.
    pub fn is_done(&self) -> bool {
        self.step <= STEP_MIN * 1.001
    }

    /// 1 to [`ROUNDS`], for the pips. A wide first round counts as round 1 too.
    pub fn number(&self) -> u8 {
        let left = (self.step / STEP_MIN).log2().round().clamp(0.0, 4.0) as u8;
        (ROUNDS + 1).saturating_sub(left).clamp(1, ROUNDS)
    }

    /// Gains of the centre: the result once [`Round::is_done`].
    pub fn gains(&self) -> Gains {
        from_uv(self.center)
    }
}

/// What `Request::ShowCalibration` asks the board to show.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CalibrationPattern {
    /// The nine candidates of [`grid_candidates`]; cell A to I on the blocks of [`cal_blocks`].
    Grid { center: [f32; 2], step: f32 },
    /// Every key one white: the result step.
    Uniform { uv: [f32; 2] },
}

impl CalibrationPattern {
    /// `u`, `v` finite and within ±1.2 for the blocks, ±[`U_MAX`] and ±[`V_MAX`] for one white; `step` from 0.05
    /// to 0.8.
    pub fn validate(&self) -> Result<(), SwitchError> {
        // Not a number is not within any limit.
        let within = |uv: &[f32; 2], u: f32, v: f32| uv[0].abs() <= u && uv[1].abs() <= v;
        match self {
            Self::Grid { center, step } => {
                if !within(center, UV_LIMIT, UV_LIMIT) {
                    return Err(SwitchError::Uv);
                }
                if !(STEP_MIN..=STEP_MAX).contains(step) {
                    return Err(SwitchError::Step);
                }
            }
            Self::Uniform { uv } if !within(uv, U_MAX, V_MAX) => return Err(SwitchError::Uv),
            Self::Uniform { .. } => {}
        }
        Ok(())
    }

    /// The colour of each cell: [`test_white`] of the candidate's gains. A uniform pattern repeats one.
    pub fn colors(&self) -> [Rgb; CELLS] {
        match self {
            Self::Grid { center, step } => {
                grid_candidates(*center, *step).map(|uv| test_white(from_uv(uv)))
            }
            Self::Uniform { uv } => [test_white(from_uv(*uv)); CELLS],
        }
    }
}

/// Checks the keys `Request::ShowCalibration` lights in plain white: no more than a setting can hold. Keys the layout
/// lacks are ignored later.
pub fn check_plain(keys: &[KeyId]) -> Result<(), SwitchError> {
    (keys.len() <= MAX_OVERRIDE_KEYS)
        .then_some(())
        .ok_or(SwitchError::TooManyKeys)
}

/// Keys count as 1u within this (key units); `RECT_TOLERANCE` is for layout overlaps, a hand-made rect is looser.
const UNIT_TOLERANCE: f32 = 0.05;
/// Keys of one row sit within this of the anchor's `y`.
const ROW_TOLERANCE: f32 = 0.25;
/// Neighbouring keys of a block touch within this.
const GAP_TOLERANCE: f32 = 0.1;

/// The keys that light cell A to I (`docs/SWITCHES.md` §5.2): in each of the rows holding `KeyQ`, `KeyA` and
/// `KeyZ`, the run of 1u keys around that key (so Tab, Caps Lock, the shifts, the navigation block and the
/// numpad are out), split by key centre into three equal bands left to right. In the middle and right band the
/// leftmost key stays off, a gap between the blocks. Cells A–C are the `KeyQ` row, D–F the `KeyA` row, G–I the
/// `KeyZ` row. A layout without those keys (a generic grid) gives empty cells: see [`cal_blocks_usable`].
pub fn cal_blocks(layout: &Layout) -> [Vec<KeyId>; CELLS] {
    let mut cells: [Vec<KeyId>; CELLS] = Default::default();
    for (row, anchor) in [KeyId::KeyQ, KeyId::KeyA, KeyId::KeyZ]
        .into_iter()
        .enumerate()
    {
        let run = unit_run(layout, anchor);
        let (Some(first), Some(last)) = (run.first(), run.last()) else {
            continue;
        };
        let range = last.1 - first.1;
        for &(id, x) in &run {
            let t = if range > 0.0 {
                (x - first.1) / range
            } else {
                0.0
            };
            // The nudge makes a key exactly on a band edge land in the right band whatever the float error.
            let band = ((t * 3.0 + 1e-4) as usize).min(2);
            cells[row * 3 + band].push(id);
        }
        for cell in &mut cells[row * 3 + 1..row * 3 + 3] {
            if !cell.is_empty() {
                cell.remove(0);
            }
        }
    }
    cells
}

/// True when every cell has at least one key: the layout can be calibrated.
pub fn cal_blocks_usable(blocks: &[Vec<KeyId>; CELLS]) -> bool {
    blocks.iter().all(|b| !b.is_empty())
}

/// `(id, centre x)` of the 1u keys in `anchor`'s row that touch each other and `anchor`, left to right.
/// Empty when the layout lacks `anchor` or it is not 1u.
fn unit_run(layout: &Layout, anchor: KeyId) -> Vec<(KeyId, f32)> {
    let Some(a) = layout.key(anchor) else {
        return Vec::new();
    };
    let unit =
        |r: &[f32; 4]| (r[2] - 1.0).abs() <= UNIT_TOLERANCE && (r[3] - 1.0).abs() <= UNIT_TOLERANCE;
    if !unit(&a.rect) {
        return Vec::new();
    }
    let mut row: Vec<_> = layout
        .keys
        .iter()
        .filter(|k| unit(&k.rect) && (k.rect[1] - a.rect[1]).abs() <= ROW_TOLERANCE)
        .collect();
    row.sort_by(|p, q| p.rect[0].total_cmp(&q.rect[0]));
    let Some(at) = row.iter().position(|k| k.id == anchor) else {
        return Vec::new();
    };
    let touches =
        |left: &[f32; 4], right: &[f32; 4]| right[0] - (left[0] + left[2]) <= GAP_TOLERANCE;
    let mut start = at;
    while start > 0 && touches(&row[start - 1].rect, &row[start].rect) {
        start -= 1;
    }
    let mut end = at;
    while end + 1 < row.len() && touches(&row[end].rect, &row[end + 1].rect) {
        end += 1;
    }
    row[start..=end]
        .iter()
        .map(|k| (k.id, k.rect[0] + k.rect[2] / 2.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::{layout::KeyDef, switches::gains::to_uv};

    fn near(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    fn ansi_60() -> Layout {
        Layout::from_json(include_str!(
            "../../../provider-wooting/layouts/wooting/60he-ansi.json"
        ))
        .unwrap()
    }

    /// Every layout file of the Wooting provider.
    fn wooting_layouts() -> Vec<(String, Layout)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../provider-wooting/layouts/wooting");
        let mut found: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .map(|p| {
                let json = std::fs::read_to_string(&p).unwrap();
                (
                    p.file_name().unwrap().to_string_lossy().into_owned(),
                    Layout::from_json(&json).unwrap(),
                )
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        assert!(
            found.len() >= 20,
            "found only {} layouts in {}",
            found.len(),
            dir.display()
        );
        found
    }

    #[test]
    fn candidates_are_the_nine_cells_row_major() {
        let c = grid_candidates([0.1, -0.2], 0.4);
        assert_eq!(c.len(), 9);
        let want = |i: f32, j: f32| [0.1 + i * 0.4, -0.2 + j * 0.4];
        for (cell, (i, j)) in [
            (-1.0, -1.0),
            (0.0, -1.0),
            (1.0, -1.0),
            (-1.0, 0.0),
            (0.0, 0.0),
            (1.0, 0.0),
            (-1.0, 1.0),
            (0.0, 1.0),
            (1.0, 1.0),
        ]
        .into_iter()
        .enumerate()
        {
            let w = want(i, j);
            assert!(
                near(c[cell][0], w[0], 1e-6) && near(c[cell][1], w[1], 1e-6),
                "cell {cell}: {:?} vs {w:?}",
                c[cell]
            );
        }
        // E is the centre; A is cooler and greener, I warmer and more magenta.
        assert_eq!(c[4], [0.1, -0.2]);
        assert!(c[0][0] < c[4][0] && c[0][1] < c[4][1]);
        assert!(c[8][0] > c[4][0] && c[8][1] > c[4][1]);
    }

    #[test]
    fn candidates_clamp_to_the_axes_limit() {
        let c = grid_candidates([1.1, -1.1], 0.8);
        assert!(c.iter().flatten().all(|x| x.abs() <= UV_LIMIT));
        assert_eq!(c[8][0], UV_LIMIT);
        assert!(near(c[8][1], -0.3, 1e-5));
        assert!(near(c[0][0], 0.3, 1e-5) && c[0][1] == -UV_LIMIT);
        assert_eq!(grid_candidates([f32::NAN, 0.0], f32::NAN)[0], [0.0, 0.0]);
    }

    #[test]
    fn rounds_follow_the_algorithm() {
        let r = Round::start([0.0, 0.0]);
        assert_eq!((r.step, r.number(), r.is_done()), (0.4, 1, false));
        let r2 = r.pick(5).unwrap(); // F: warmer
        assert!(near(r2.center[0], 0.4, 1e-6) && near(r2.center[1], 0.0, 1e-6));
        assert_eq!((r2.step, r2.number()), (0.2, 2));
        let r3 = r2.pick(0).unwrap();
        assert_eq!((r3.step, r3.number(), r3.is_done()), (0.1, 3, false));
        let done = r3.pick(4).unwrap();
        assert!(
            done.is_done() && done.number() == 3 && done.step == STEP_MIN,
            "{done:?}"
        );
        assert_eq!(done.pick(0), None, "no pick after the last round");
        assert_eq!(r.pick(9), None);
        assert_eq!(done.gains(), from_uv(done.center));
        // The halved steps are exactly what the daemon accepts.
        CalibrationPattern::Grid {
            center: r3.center,
            step: r3.step,
        }
        .validate()
        .unwrap();
        CalibrationPattern::Grid {
            center: done.center,
            step: done.step,
        }
        .validate()
        .unwrap();
    }

    #[test]
    fn none_look_white_repeats_round_one_wide_once() {
        let r = Round::start([0.2, 0.1]);
        let wide = r.wider().unwrap();
        assert_eq!(
            (wide.center, wide.step, wide.number()),
            (r.center, STEP_WIDE, 1)
        );
        assert_eq!(wide.wider(), None);
        assert_eq!(
            wide.pick(4).unwrap().wider(),
            None,
            "the pick after the wide round is back at the start step, but it was offered once"
        );
        assert_eq!(r.pick(2).unwrap().wider(), None, "only round 1 has it");
        // From the wide round the picks take four steps to the same final resolution.
        let mut round = wide;
        let mut picks = 0;
        while let Some(next) = round.pick(4) {
            round = next;
            picks += 1;
        }
        assert_eq!(picks, 4);
        assert!(round.is_done());
    }

    #[test]
    fn start_clamps_the_centre() {
        assert_eq!(Round::start([5.0, -5.0]).center, [UV_LIMIT, -UV_LIMIT]);
        assert_eq!(Round::start([f32::NAN, 0.3]).center, [0.0, 0.3]);
    }

    /// The user picks, per axis, the candidate nearest the target.
    fn run_to(start: [f32; 2], target: [f32; 2]) -> Round {
        let mut round = Round::start(start);
        let mut rounds = 0;
        while !round.is_done() {
            let cand = round.candidates();
            let cell = (0..CELLS)
                .min_by(|&p, &q| {
                    let d = |c: [f32; 2]| (c[0] - target[0]).abs().max((c[1] - target[1]).abs());
                    d(cand[p]).total_cmp(&d(cand[q]))
                })
                .unwrap();
            round = round.pick(cell).unwrap();
            rounds += 1;
        }
        assert_eq!(rounds, ROUNDS);
        round
    }

    #[test]
    fn three_rounds_converge_on_any_target_within_reach_from_any_start() {
        // Starts over the whole plane, targets over the 0.7 the three steps reach (and the plane's limit).
        let starts: Vec<f32> = (-12..=12).map(|i| i as f32 * 0.1).collect();
        let offsets: Vec<f32> = (-14..=14).map(|i| i as f32 * 0.05).collect();
        let mut worst = 0.0_f32;
        let mut runs = 0;
        for &su in &starts {
            for &sv in &starts {
                for &ou in &offsets {
                    for &ov in &offsets {
                        let target = [su + ou, sv + ov];
                        if target.iter().any(|t| t.abs() > UV_LIMIT) {
                            continue;
                        }
                        let end = run_to([su, sv], target);
                        let err = (end.center[0] - target[0])
                            .abs()
                            .max((end.center[1] - target[1]).abs());
                        assert!(
                            err <= 0.05 + 1e-4,
                            "start ({su}, {sv}) target {target:?} ended {:?} ({err})",
                            end.center
                        );
                        worst = worst.max(err);
                        runs += 1;
                    }
                }
            }
        }
        assert!(runs > 100_000, "{runs} runs");
        assert!(worst > 0.04, "the bound is tight, so the test is: {worst}");
    }

    #[test]
    fn the_found_point_gives_the_gains_of_the_target() {
        // A cyan cast: the user looks for (0.3, 0.3) and ends within 3.5 % of those gains.
        let end = run_to([0.0, 0.0], [0.3, 0.3]);
        let (got, want) = (end.gains(), from_uv([0.3, 0.3]));
        for c in 0..3 {
            assert!(near(got[c], want[c], 0.035), "{got:?} vs {want:?}");
        }
        let back = to_uv(got);
        assert!(near(back[0], 0.3, 0.05) && near(back[1], 0.3, 0.05));
    }

    #[test]
    fn pattern_validation_and_colors() {
        let ok = CalibrationPattern::Grid {
            center: [0.3, -1.2],
            step: 0.4,
        };
        ok.validate().unwrap();
        for step in [0.05, 0.8] {
            CalibrationPattern::Grid {
                center: [0.0, 0.0],
                step,
            }
            .validate()
            .unwrap();
        }
        for step in [0.04, 0.81, f32::NAN, 0.0, -0.4] {
            assert_eq!(
                CalibrationPattern::Grid {
                    center: [0.0; 2],
                    step
                }
                .validate(),
                Err(SwitchError::Step),
                "{step}"
            );
        }
        for uv in [
            [1.01, 0.0],
            [0.0, -2.01],
            [f32::NAN, 0.0],
            [0.0, f32::INFINITY],
        ] {
            assert_eq!(
                CalibrationPattern::Uniform { uv }.validate(),
                Err(SwitchError::Uv)
            );
        }
        for uv in [
            [1.21, 0.0],
            [0.0, -1.21],
            [f32::NAN, 0.0],
            [0.0, f32::INFINITY],
        ] {
            assert_eq!(
                CalibrationPattern::Grid {
                    center: uv,
                    step: 0.4
                }
                .validate(),
                Err(SwitchError::Uv)
            );
        }
        for uv in [[1.0, -1.0], [0.0, 2.0], [0.0, -2.0]] {
            CalibrationPattern::Uniform { uv }.validate().unwrap();
        }
        check_plain(&[KeyId::Space; MAX_OVERRIDE_KEYS]).unwrap();
        assert_eq!(
            check_plain(&[KeyId::Space; MAX_OVERRIDE_KEYS + 1]),
            Err(SwitchError::TooManyKeys)
        );

        let grid = CalibrationPattern::Grid {
            center: [0.0, 0.0],
            step: 0.4,
        }
        .colors();
        assert_eq!(
            grid[4],
            Rgb::new(160, 160, 160),
            "the centre is the neutral white at 63 %"
        );
        assert!(grid[8].r > grid[8].b, "warmer: less blue than red");
        assert!(
            grid[0].r < grid[0].b,
            "cooler: less red than blue: {:?}",
            grid[0]
        );
        let uniform = CalibrationPattern::Uniform { uv: [0.3, 0.3] }.colors();
        assert!(uniform.iter().all(|c| *c == uniform[0]));
        assert_eq!(uniform[0], test_white(from_uv([0.3, 0.3])));
        assert!(uniform[0].r == 160 && uniform[0].g < 160);
    }

    #[test]
    fn blocks_on_the_60_percent_layout() {
        let blocks = cal_blocks(&ansi_60());
        use KeyId::*;
        let want: [&[KeyId]; 9] = [
            &[KeyQ, KeyW, KeyE, KeyR],
            &[KeyY, KeyU, KeyI],
            &[KeyP, BracketLeft, BracketRight],
            &[KeyA, KeyS, KeyD, KeyF],
            &[KeyH, KeyJ],
            &[KeyL, Semicolon, Quote],
            &[KeyZ, KeyX, KeyC],
            &[KeyB, KeyN],
            &[Comma, Period, Slash],
        ];
        for (cell, want) in want.iter().enumerate() {
            assert_eq!(blocks[cell], *want, "cell {}", (b'A' + cell as u8) as char);
        }
        assert!(cal_blocks_usable(&blocks));
    }

    #[test]
    fn blocks_on_a_full_size_layout_stay_on_the_letter_rows() {
        let json = include_str!("../../../provider-wooting/layouts/wooting/two-he-ansi.json");
        let layout = Layout::from_json(json).unwrap();
        let blocks = cal_blocks(&layout);
        assert!(cal_blocks_usable(&blocks));
        // Navigation keys and the numpad share these rows, but never light.
        let lit: Vec<KeyId> = blocks.iter().flatten().copied().collect();
        for out in [
            KeyId::Numpad7,
            KeyId::Numpad4,
            KeyId::Numpad1,
            KeyId::Delete,
            KeyId::ArrowUp,
            KeyId::Tab,
            KeyId::CapsLock,
            KeyId::ShiftLeft,
            KeyId::Backslash,
            KeyId::Enter,
        ] {
            assert!(!lit.contains(&out), "{out} must stay off");
        }
        assert_eq!(blocks[0][0], KeyId::KeyQ);
        // The same letters as the 60 % board: the nav block does not widen the bands.
        assert_eq!(blocks, cal_blocks(&ansi_60()));
    }

    #[test]
    fn every_wooting_layout_with_letter_rows_has_nine_small_cells() {
        let mut checked = 0;
        for (name, layout) in wooting_layouts() {
            let blocks = cal_blocks(&layout);
            if layout.key(KeyId::KeyQ).is_none() {
                // The UwU boards: no letters, nothing to calibrate on.
                assert!(!cal_blocks_usable(&blocks), "{name}");
                assert!(blocks.iter().all(Vec::is_empty), "{name}");
                continue;
            }
            checked += 1;
            let mut seen = std::collections::BTreeSet::new();
            for (cell, keys) in blocks.iter().enumerate() {
                assert!(
                    (2..=4).contains(&keys.len()),
                    "{name} cell {cell}: {keys:?}"
                );
                for key in keys {
                    assert!(seen.insert(*key), "{name}: {key} in two cells");
                    let def = layout.key(*key).unwrap();
                    assert!(
                        near(def.rect[2], 1.0, UNIT_TOLERANCE),
                        "{name}: {key} is not 1u"
                    );
                }
                // A block is one contiguous run: nothing between its first and last key.
                let xs: Vec<f32> = keys
                    .iter()
                    .map(|k| layout.key(*k).unwrap().rect[0])
                    .collect();
                assert!(
                    xs.windows(2)
                        .all(|w| w[1] > w[0] && w[1] - w[0] <= 1.0 + GAP_TOLERANCE),
                    "{name} cell {cell}"
                );
            }
            // Rows: cells A-C on the Q row, D-F on A, G-I on Z.
            for (row, anchor) in [KeyId::KeyQ, KeyId::KeyA, KeyId::KeyZ]
                .into_iter()
                .enumerate()
            {
                let y = layout.key(anchor).unwrap().rect[1];
                for key in blocks[row * 3..row * 3 + 3].iter().flatten() {
                    assert!(
                        near(layout.key(*key).unwrap().rect[1], y, ROW_TOLERANCE),
                        "{name}: {key}"
                    );
                }
            }
            // Left to right, band by band.
            let first = |c: usize| layout.key(blocks[c][0]).unwrap().rect[0];
            for row in 0..3 {
                assert!(
                    first(row * 3) < first(row * 3 + 1) && first(row * 3 + 1) < first(row * 3 + 2),
                    "{name} row {row}"
                );
            }
        }
        assert!(checked >= 20, "{checked}");
    }

    #[test]
    fn generic_grids_and_odd_layouts_give_empty_cells() {
        let grid = Layout::generic_grid(6, 21);
        let blocks = cal_blocks(&grid);
        assert!(blocks.iter().all(Vec::is_empty));
        assert!(!cal_blocks_usable(&blocks));

        // A Q that is not 1u gives nothing for its row; the other rows still work.
        let mut layout = ansi_60();
        layout
            .keys
            .iter_mut()
            .find(|k| k.id == KeyId::KeyQ)
            .unwrap()
            .rect[2] = 1.5;
        let blocks = cal_blocks(&layout);
        assert!(blocks[..3].iter().all(Vec::is_empty) && !blocks[3].is_empty());

        // A single key in a row: its band lists it, the gaps drop the rest.
        let one = Layout {
            keys: vec![KeyDef {
                id: KeyId::KeyQ,
                label: "Q".into(),
                rect: [0.0, 0.0, 1.0, 1.0],
                matrix: (0, 0),
            }],
            ..Layout::generic_grid(1, 1)
        };
        let blocks = cal_blocks(&one);
        assert_eq!(blocks[0], [KeyId::KeyQ]);
        assert!(!cal_blocks_usable(&blocks));
    }
}
