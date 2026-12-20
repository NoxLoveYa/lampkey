//! What one keyboard shows: the compositor built from the profile for that keyboard's layout, the last frame it
//! made, and when it must render again. Pure bookkeeping on the engine clock (a `Duration`), so the pacing is
//! tested with made-up times.

use std::time::Duration;

use effects::{Compositor, KeyGrid, Next};
use led_core::{Frame, KeyEvent, KeyId, Layer, Layout};

/// The part of the compositor the engine uses. Tests plug in their own to get animated and reactive profiles
/// without depending on the effects' output.
pub trait Renderer: Send {
    fn render(&mut self, ctx: &effects::FrameCtx) -> (Frame, Next);
    fn needs_input(&self) -> bool;
}

impl Renderer for Compositor {
    fn render(&mut self, ctx: &effects::FrameCtx) -> (Frame, Next) {
        Compositor::render(self, ctx)
    }

    fn needs_input(&self) -> bool {
        Compositor::needs_input(self)
    }
}

/// Builds the renderer for a profile's layers.
pub type RendererFactory = fn(&[Layer]) -> Box<dyn Renderer>;

pub fn compositor(layers: &[Layer]) -> Box<dyn Renderer> {
    Box::new(Compositor::new(layers))
}

/// Key events kept for the next render. An effect that never renders cannot make this grow without bound.
const MAX_PENDING_INPUT: usize = 256;

pub struct Scene {
    /// The layout the grid was made from: a layout change makes a new scene.
    pub layout_id: String,
    grid: KeyGrid,
    renderer: Box<dyn Renderer>,
    listens: bool,
    last_t: Option<Duration>,
    next: Next,
    input: Vec<KeyEvent>,
    /// The last frame, before brightness. What the preview shows.
    pub raw: Frame,
    /// The frame and keys down last pushed to the preview subscribers: an unchanged state is not sent again.
    pub last_preview: Option<(Frame, Vec<KeyId>)>,
    /// Whether the device was up when the engine last looked: a scene that comes up renders at once. False for a new scene.
    pub connected: bool,
    /// A write error was logged and no write has worked since.
    pub write_failed: bool,
}

impl Scene {
    pub fn new(layout: &Layout, renderer: Box<dyn Renderer>) -> Self {
        Self {
            layout_id: layout.id.clone(),
            grid: KeyGrid::from_layout(layout),
            listens: renderer.needs_input(),
            renderer,
            last_t: None,
            next: Next::Static,
            input: Vec::new(),
            raw: Frame::default(),
            last_preview: None,
            connected: false,
            write_failed: false,
        }
    }

    /// Renders at `t` and takes what came in since the last render.
    pub fn render(&mut self, t: Duration) {
        let dt = self
            .last_t
            .map_or(Duration::ZERO, |last| t.saturating_sub(last));
        let ctx = self.grid.ctx(t, dt, &self.input);
        let (frame, next) = self.renderer.render(&ctx);
        self.raw = frame;
        self.next = next;
        self.last_t = Some(t);
        self.input.clear();
    }

    /// Queues a key event for the next render. Nothing is kept when no effect reads keys.
    pub fn push_input(&mut self, event: KeyEvent) {
        if !self.listens {
            return;
        }
        if self.input.len() == MAX_PENDING_INPUT {
            self.input.remove(0);
        }
        self.input.push(event);
    }

    /// When to render next, on the engine clock: the effect's own time, or right away for waiting key events,
    /// never sooner than `interval` after the last render (the frame rate cap). `None`: no timer.
    pub fn due(&self, interval: Duration) -> Option<Duration> {
        let earliest = self.last_t.map_or(Duration::ZERO, |t| t + interval);
        let timed = match self.next {
            Next::At(t) => Some(t.max(earliest)),
            Next::Static | Next::OnInput => None,
        };
        let on_input = (!self.input.is_empty()).then_some(earliest);
        match (timed, on_input) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

/// One frame period at `fps`.
pub fn interval(fps: u32) -> Duration {
    Duration::from_secs(1) / fps.max(1)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use effects::FrameCtx;
    use led_core::{KeyId, KeyState};

    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    type Renders = Arc<Mutex<Vec<(Duration, Duration, usize)>>>;

    /// Returns a fixed `Next` and records what it was given: time, delta and the number of key events.
    struct Script {
        next: Next,
        input: bool,
        renders: Renders,
    }

    impl Renderer for Script {
        fn render(&mut self, ctx: &FrameCtx) -> (Frame, Next) {
            self.renders
                .lock()
                .unwrap()
                .push((ctx.t, ctx.dt, ctx.input.len()));
            (
                Frame::filled(ctx.keys.len(), led_core::Rgb::WHITE),
                self.next,
            )
        }

        fn needs_input(&self) -> bool {
            self.input
        }
    }

    fn scripted(next: Next, input: bool) -> (Scene, Renders) {
        let renders = Renders::default();
        let script = Script {
            next,
            input,
            renders: Arc::clone(&renders),
        };
        (
            Scene::new(&Layout::generic_grid(1, 3), Box::new(script)),
            renders,
        )
    }

    fn scene(next: Next, input: bool) -> Scene {
        scripted(next, input).0
    }

    fn press(t: Duration) -> KeyEvent {
        KeyEvent {
            key: KeyId::Grid(0),
            state: KeyState::Down,
            t,
        }
    }

    #[test]
    fn static_and_idle_reactive_scenes_have_no_timer() {
        for next in [Next::Static, Next::OnInput] {
            let mut s = scene(next, false);
            s.render(ms(5));
            assert_eq!(s.due(interval(30)), None, "{next:?}");
        }
    }

    #[test]
    fn an_animated_scene_waits_for_its_time_but_never_beats_the_frame_rate() {
        let mut s = scene(Next::At(ms(1010)), false);
        s.render(ms(1000));
        // 15 fps: 66.6 ms between frames, so the effect's 10 ms is too soon.
        assert_eq!(s.due(interval(15)), Some(ms(1000) + interval(15)));
        // 60 fps: 16.6 ms, still later than 10 ms.
        assert_eq!(s.due(interval(60)), Some(ms(1000) + interval(60)));

        let mut s = scene(Next::At(ms(1500)), false);
        s.render(ms(1000));
        assert_eq!(s.due(interval(30)), Some(ms(1500)), "a later time is kept");
    }

    #[test]
    fn a_scene_that_never_rendered_is_due_now() {
        let mut s = scene(Next::OnInput, true);
        s.push_input(press(ms(1)));
        assert_eq!(s.due(interval(30)), Some(Duration::ZERO));
    }

    #[test]
    fn key_events_make_a_reactive_scene_due_at_the_next_frame_slot() {
        let mut s = scene(Next::OnInput, true);
        s.render(ms(100));
        assert_eq!(s.due(interval(30)), None);
        s.push_input(press(ms(120)));
        assert_eq!(s.due(interval(30)), Some(ms(100) + interval(30)));
        // Rendering takes the events.
        s.render(ms(140));
        assert_eq!(s.due(interval(30)), None);
    }

    #[test]
    fn the_earlier_of_the_timer_and_waiting_input_wins() {
        let mut s = scene(Next::At(ms(900)), true);
        s.render(ms(100));
        s.push_input(press(ms(110)));
        assert_eq!(s.due(interval(30)), Some(ms(100) + interval(30)));
    }

    #[test]
    fn scenes_that_ignore_keys_keep_none() {
        let mut s = scene(Next::Static, false);
        s.render(ms(1));
        s.push_input(press(ms(2)));
        assert_eq!(s.due(interval(30)), None);
        assert!(s.input.is_empty());
    }

    #[test]
    fn render_passes_time_delta_and_input() {
        let (mut s, renders) = scripted(Next::OnInput, true);
        s.push_input(press(ms(5)));
        s.render(ms(100));
        s.render(ms(160));
        assert_eq!(s.raw.len(), 3);
        assert_eq!(
            *renders.lock().unwrap(),
            [(ms(100), ms(0), 1), (ms(160), ms(60), 0)]
        );
    }

    #[test]
    fn pending_input_is_bounded() {
        let mut s = scene(Next::OnInput, true);
        for i in 0..(MAX_PENDING_INPUT as u64 + 10) {
            s.push_input(press(ms(i)));
        }
        assert_eq!(s.input.len(), MAX_PENDING_INPUT);
        assert_eq!(s.input[0].t, ms(10), "the oldest events are dropped");
    }

    #[test]
    fn interval_is_one_over_fps() {
        assert_eq!(interval(60), Duration::from_secs(1) / 60);
        assert_eq!(interval(0), Duration::from_secs(1), "never divides by zero");
    }
}
