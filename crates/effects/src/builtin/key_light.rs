//! What a pressed key looks like over time, shared by the reactive effects: full while held, then an
//! ease-out fade from the release.

use std::time::Duration;

use crate::FrameCtx;
use led_core::KeyState;

/// Fade length at speed 1.0; a faster effect fades sooner.
const FADE_SECS: f32 = 1.1;

#[derive(Clone, Copy)]
enum State {
    Idle,
    Held,
    /// Released at this time (the event's time, not the frame's).
    Fading(Duration),
}

pub(crate) struct KeyLight {
    /// One per frame slot; sized on the first render, then reused.
    states: Vec<State>,
    fade: f32,
}

impl KeyLight {
    pub(crate) fn new(speed: f32) -> Self {
        Self {
            states: Vec::new(),
            fade: FADE_SECS / speed,
        }
    }

    /// Takes the frame's key events. `on_down` is called with the slot and time of each press.
    pub(crate) fn apply(&mut self, ctx: &FrameCtx, mut on_down: impl FnMut(usize, Duration)) {
        if self.states.len() != ctx.keys.len() {
            self.states.resize(ctx.keys.len(), State::Idle);
        }
        for ev in ctx.input {
            let Some(slot) = ctx.keys.iter().position(|k| *k == ev.key) else {
                continue;
            };
            match (ev.state, self.states[slot]) {
                (KeyState::Down, _) => {
                    self.states[slot] = State::Held;
                    on_down(slot, ev.t);
                }
                (KeyState::Up, State::Held) => self.states[slot] = State::Fading(ev.t),
                // A release with no press seen (started mid-press): nothing is lit.
                (KeyState::Up, _) => {}
            }
        }
    }

    /// Retires finished fades. True while any key is still fading: the effect needs another frame.
    pub(crate) fn settle(&mut self, t: Duration) -> bool {
        let mut fading = false;
        for state in &mut self.states {
            if let State::Fading(up) = *state {
                if t.saturating_sub(up).as_secs_f32() >= self.fade {
                    *state = State::Idle;
                } else {
                    fading = true;
                }
            }
        }
        fading
    }

    /// Light of a slot at `t`, `0.0..=1.0`: 1 while held, then `(1 - x)^2` over the fade.
    pub(crate) fn level(&self, slot: usize, t: Duration) -> f32 {
        match self.states.get(slot) {
            Some(State::Held) => 1.0,
            Some(State::Fading(_)) => {
                let x = self.progress(slot, t);
                (1.0 - x) * (1.0 - x)
            }
            _ => 0.0,
        }
    }

    /// How far a slot's fade has come at `t`, `0.0..=1.0`: 0 while held (and idle), 1 at the end.
    /// Effects read their color list at this position.
    pub(crate) fn progress(&self, slot: usize, t: Duration) -> f32 {
        match self.states.get(slot) {
            Some(State::Fading(up)) => (t.saturating_sub(*up).as_secs_f32() / self.fade).min(1.0),
            _ => 0.0,
        }
    }
}

/// Coverage of a light level as alpha.
pub(crate) fn alpha(level: f32) -> u8 {
    (level.clamp(0.0, 1.0) * 255.0).round() as u8
}
