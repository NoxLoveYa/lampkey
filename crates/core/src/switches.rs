//! Switch colour correction (`docs/SWITCHES.md`): some switch housings tint the LED light, so the
//! daemon scales each colour channel of the frame it sends to the keyboard by three gains.
//! Everything here is pure: the daemon stage, the `switches/` data, CI and the GUI build on it.
//!
//! | Module | What |
//! |---|---|
//! | [`gains`] | the gain model (`[r, g, b]`, largest 1.0), the `u`/`v` calibration axes, median, `factors` |
//! | [`builtin`] | the switch list embedded from `switches/index.json` ([`builtin_index`]) |
//! | [`file`] | `switches/<maker>/<slug>.json`: calibrations, and the status rule CI derives |
//! | [`setting`] | what `devices.json` stores per board (`SwitchSetting`, per-key map) and its compiled form [`Correction`] |
//! | [`calibration`] | the by-eye 3 x 3 search, the lit blocks on the board, the `ShowCalibration` pattern |
//!
//! The online list is in [`crate::switch_index`].

pub mod builtin;
pub mod calibration;
pub mod file;
pub mod gains;
pub mod setting;

pub use builtin::builtin_index;
pub use calibration::{
    CELLS, CalibrationPattern, ROUNDS, Round, STEP_MAX, STEP_MIN, STEP_START, STEP_WIDE,
    cal_blocks, cal_blocks_usable, check_plain, grid_candidates,
};
pub use file::{
    AGREE, Calibration, How, MAX_CALIBRATIONS, MAX_TEXT, RESERVED_MAKERS, SWITCH_FILE_LIMIT,
    SWITCH_SCHEMA, Status, Summary, SwitchFile, is_reserved_maker, slugify, status_of,
    valid_switch_id,
};
pub use gains::{
    GAIN_MIN, GAIN_TOLERANCE, Gains, NEUTRAL, TEST_LEVEL, U_MAX, UV_LIMIT, V_MAX, check_gains,
    factors, from_uv, median, normalise, test_white, to_uv,
};
pub use setting::{Correction, KeySwitch, MAX_OVERRIDE_KEYS, SwitchSetting};

/// Why a switch file, setting or pattern is refused: the first problem found, in plain words.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SwitchError {
    #[error("gains must be three finite numbers from 0.25 to 1.0 with the largest at 1.0")]
    Gains,
    #[error("`id` must look like maker/slug, each part 1 to 48 characters of a-z, 0-9, '-'")]
    Id,
    #[error("{field} must have {min} to {MAX_TEXT} characters and no control characters")]
    Text { field: &'static str, min: usize },
    #[error("more than {MAX_CALIBRATIONS} calibrations")]
    TooManyCalibrations,
    #[error("`date` must look like 2026-12-21")]
    Date,
    #[error("`board` must be a layout id such as wooting/60he-ansi")]
    Board,
    #[error("`instrument` is required for a meter calibration and for no other")]
    Instrument,
    #[error("more than {MAX_OVERRIDE_KEYS} per-key corrections")]
    TooManyKeys,
    #[error("the colour axes must be finite and in range")]
    Uv,
    #[error("`step` must be 0.05 to 0.8")]
    Step,
    #[error("the file is {size} bytes, over the {limit} byte limit")]
    TooLarge { size: usize, limit: usize },
    #[error("not a valid switch file: {0}")]
    Json(String),
    #[error("the file has schema {found}, this build reads {SWITCH_SCHEMA}")]
    UnknownSchema { found: u32 },
}

impl From<serde_json::Error> for SwitchError {
    fn from(e: serde_json::Error) -> Self {
        SwitchError::Json(e.to_string())
    }
}
