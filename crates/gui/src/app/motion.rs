//! The one timer of the window. It runs only while something on screen moves: the stage, a cover, or a picture of the
//! screens from before v3.

use std::time::Duration;

use slint::TimerMode;

use super::App;

/// About 30 frames a second.
pub(crate) const TICK: Duration = Duration::from_millis(33);
/// After a pause (a menu that held the event loop) the pictures go on where they were instead of jumping.
const LONGEST: Duration = Duration::from_millis(100);

impl App {
    /// False while everything rests: the window is out of sight, a dialog lies over it, or the OS asks for no motion.
    pub(crate) fn may_move(&self) -> bool {
        let s = self.state.borrow();
        s.window_visible && !s.shell.veiled && !s.shell.reduced_motion
    }

    /// A steady clock; tests have their own.
    pub(super) fn now(&self) -> Duration {
        Duration::from_millis(self.host.monotonic_ms())
    }

    fn needs_ticks(&self) -> bool {
        self.covers_wait()
            || self.may_move()
                && (self.stage_moves() || self.covers_move() || self.state.borrow().anim.plays())
    }

    /// Starts or stops the timer. Call it when something begins or ends to move.
    pub(crate) fn update_motion(&self) {
        if !self.needs_ticks() {
            self.motion_timer.stop();
            return;
        }
        if self.motion_timer.running() {
            return;
        }
        self.last_tick.set(self.now());
        let weak = self.me.clone();
        self.motion_timer.start(TimerMode::Repeated, TICK, move || {
            if let Some(app) = weak.upgrade() {
                app.tick();
            }
        });
    }

    fn tick(&self) {
        let now = self.now();
        let passed = now.saturating_sub(self.last_tick.replace(now)).min(LONGEST);
        let count = self.ticks.get().wrapping_add(1);
        self.ticks.set(count);
        if self.may_move() {
            self.clock.set(self.clock.get() + passed);
            self.tick_stage(passed);
            // The screens from before v3 are made for half the frames.
            if count.is_multiple_of(2) && self.state.borrow().anim.plays() {
                self.anim_tick();
            }
        }
        self.tick_covers();
        self.update_motion();
    }

    /// For tests: the timer runs.
    #[doc(hidden)]
    pub fn is_moving(&self) -> bool {
        self.motion_timer.running()
    }
}
