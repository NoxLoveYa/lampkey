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
    ///
    /// An event lights every slot of its physical key (`KeyId::base`): a `Space` press lights every slot
    /// under a segmented space bar, and calls `on_down` for each, so a ripple starts one ring per LED.
    pub(crate) fn apply(&mut self, ctx: &FrameCtx, mut on_down: impl FnMut(usize, Duration)) {
        if self.states.len() != ctx.keys.len() {
            self.states.resize(ctx.keys.len(), State::Idle);
        }
        for ev in ctx.input {
            let slots = ctx
                .keys
                .iter()
                .enumerate()
                .filter(|(_, k)| k.base() == ev.key.base())
                .map(|(slot, _)| slot);
            for slot in slots {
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

#[cfg(test)]
mod tests {
    use led_core::KeyId;

    use super::*;
    use crate::testing::{bar_grid, named, params};

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn press(
        light: &mut KeyLight,
        grid: &crate::KeyGrid,
        events: &[led_core::KeyEvent],
    ) -> Vec<usize> {
        let mut downs = Vec::new();
        light.apply(&grid.ctx(ms(0), ms(0), events), |slot, _| downs.push(slot));
        downs
    }

    #[test]
    fn a_space_press_lights_the_four_lights_of_a_60he_plus_in_the_first_frame() {
        let layout = crate::testing::board_60();
        let grid = crate::KeyGrid::from_layout(&layout);
        let bar: Vec<usize> = layout.slots(KeyId::Space).collect();
        assert_eq!(bar.len(), 4);
        let down = [named(KeyId::Space, KeyState::Down, ms(0))];
        assert_eq!(press(&mut KeyLight::new(1.0), &grid, &down), bar);
        let fade: Box<dyn crate::Effect> = Box::new(crate::builtin::fade::Fade::new(params(
            vec![led_core::Rgb::WHITE],
            1.0,
        )));
        let ripple: Box<dyn crate::Effect> = Box::new(crate::builtin::ripple::Ripple::new(params(
            vec![led_core::Rgb::WHITE],
            1.0,
        )));
        for mut effect in [fade, ripple] {
            let (out, _) = crate::testing::render(effect.as_mut(), &grid, ms(0), &down);
            assert!(bar.iter().all(|&slot| out[slot].a == 255), "{out:?}");
        }
    }

    #[test]
    fn a_space_press_lights_all_five_slots_of_a_segmented_bar() {
        let grid = bar_grid(true);
        let mut light = KeyLight::new(1.0);
        let down = named(KeyId::Space, KeyState::Down, ms(0));
        assert_eq!(
            press(&mut light, &grid, &[down]),
            [1, 2, 3, 4, 5],
            "one on_down per LED"
        );
        assert_eq!(light.level(0, ms(0)), 0.0, "KeyA stays dark");
        assert!((1..=5).all(|slot| light.level(slot, ms(0)) == 1.0));
        // The release starts the fade of all 5.
        let up = named(KeyId::Space, KeyState::Up, ms(100));
        assert!(press(&mut light, &grid, &[up]).is_empty());
        assert!(
            (1..=5)
                .all(|slot| light.level(slot, ms(600)) < 1.0 && light.level(slot, ms(600)) > 0.0)
        );
        assert!(light.settle(ms(600)));
        assert!(!light.settle(ms(5000)));
    }

    #[test]
    fn a_press_on_one_segment_lights_the_whole_bar_and_a_one_led_bar_lights_its_key() {
        let grid = bar_grid(true);
        let mut light = KeyLight::new(1.0);
        let down = named(KeyId::SpaceLed(4), KeyState::Down, ms(0));
        assert_eq!(press(&mut light, &grid, &[down]), [1, 2, 3, 4, 5]);
        // `Space.n` on a one-LED board is the physical key.
        let one = bar_grid(false);
        let mut light = KeyLight::new(1.0);
        assert_eq!(press(&mut light, &one, &[down]), [1]);
        let a = named(KeyId::KeyA, KeyState::Down, ms(0));
        assert_eq!(press(&mut KeyLight::new(1.0), &grid, &[a]), [0]);
    }
}
