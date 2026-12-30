//! What one keyboard shows: the compositor built from the profile for that keyboard's layout, the last frame it
//! made, and when it must render again. Pure bookkeeping on the engine clock (a `Duration`), so the pacing is
//! tested with made-up times.

use std::time::Duration;

use super::sleep::{Levels, Place};
use effects::{Compositor, KeyGrid, Next};
use led_core::{Frame, KeyEvent, KeyId, Layer, Layout};

/// The part of the compositor the engine uses. Tests plug in their own to get animated and reactive profiles
/// without depending on the effects' output.
pub trait Renderer: Send {
    fn render(&mut self, ctx: &effects::FrameCtx) -> (Frame, Next);
    fn needs_input(&self) -> bool;
    /// Whether the last render had a fade or ripple in flight: the scene then runs at [`REACTIVE_FPS`].
    fn reactive_animating(&self) -> bool {
        false
    }
}

impl Renderer for Compositor {
    fn render(&mut self, ctx: &effects::FrameCtx) -> (Frame, Next) {
        Compositor::render(self, ctx)
    }

    fn needs_input(&self) -> bool {
        Compositor::needs_input(self)
    }

    fn reactive_animating(&self) -> bool {
        Compositor::reactive_animating(self)
    }
}

/// The rate a scene runs at while a reactive effect animates and when a key waits to be shown, whatever the
/// frame rate cap: a fade that steps at 15 fps looks broken. The device's own maximum still applies.
pub const REACTIVE_FPS: u32 = 60;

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
    /// The place of the Caps Lock key in a frame.
    pub caps_lock: Option<usize>,
    /// The key of each light, in the order of a frame.
    pub keys: Vec<KeyId>,
    /// What the sleep mode leaves of each light.
    pub levels: Levels,
    /// The sleep light ([`super::sleep::Sleep::revision`]) of the last frame made, and when that was.
    pub lit: u32,
    pub lit_at: Option<Duration>,
    /// When a frame last went to the board, on the engine clock.
    pub wrote_at: Option<Duration>,
    renderer: Box<dyn Renderer>,
    /// Whether an effect of this scene reads keys.
    pub listens: bool,
    last_t: Option<Duration>,
    next: Next,
    /// A reactive effect was animating at the last render: the scene runs at the reactive rate until it stops.
    reactive: bool,
    input: Vec<KeyEvent>,
    /// The last frame, before brightness. What the preview shows.
    pub raw: Frame,
    /// The frame and keys down last pushed to the preview subscribers: an unchanged state is not sent again.
    pub last_preview: Option<(Frame, Vec<KeyId>)>,
    /// Whether the device was up when the engine last looked: a scene that comes up renders at once. False for a new scene.
    pub connected: bool,
    /// A write error was logged and no write has worked since.
    pub write_failed: bool,
    /// The last frame written went out as moving (the scene had a timer): the next still one must be written even
    /// when equal.
    pub sent_moving: bool,
}

impl Scene {
    pub fn new(layout: &Layout, renderer: Box<dyn Renderer>) -> Self {
        Self {
            layout_id: layout.id.clone(),
            grid: KeyGrid::from_layout(layout),
            caps_lock: layout.keys.iter().position(|k| k.id == KeyId::CapsLock),
            keys: layout.keys.iter().map(|k| k.id).collect(),
            levels: Levels::new(
                layout
                    .keys
                    .iter()
                    .map(|k| Place::new(k.rect, layout.size))
                    .collect(),
            ),
            lit: 0,
            lit_at: None,
            wrote_at: None,
            listens: renderer.needs_input(),
            renderer,
            last_t: None,
            next: Next::Static,
            reactive: false,
            input: Vec::new(),
            raw: Frame::default(),
            last_preview: None,
            connected: false,
            write_failed: false,
            sent_moving: false,
        }
    }

    /// Whether the last render left the scene waiting (no timer): its frame stays until something happens.
    pub fn still(&self) -> bool {
        !matches!(self.next, Next::At(_))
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
        self.reactive = self.renderer.reactive_animating();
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
    /// never sooner than `interval` after the last render (the frame rate cap). `fast` is the shorter interval
    /// for a reactive effect: it replaces `interval` while one animates, and spaces the frames key events wait for.
    /// `None`: no timer.
    pub fn due(&self, interval: Duration, fast: Duration) -> Option<Duration> {
        let after = |gap: Duration| self.last_t.map_or(Duration::ZERO, |t| t + gap);
        let earliest = after(if self.reactive { fast } else { interval });
        let timed = match self.next {
            Next::At(t) => Some(t.max(earliest)),
            Next::Static | Next::OnInput => None,
        };
        let on_input = (!self.input.is_empty()).then(|| after(fast));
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
        reactive: bool,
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

        fn reactive_animating(&self) -> bool {
            self.reactive
        }
    }

    fn scripted(next: Next, input: bool) -> (Scene, Renders) {
        scripted_reactive(next, input, false)
    }

    fn scripted_reactive(next: Next, input: bool, reactive: bool) -> (Scene, Renders) {
        let renders = Renders::default();
        let script = Script {
            next,
            input,
            reactive,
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

    /// The scene's next render with the cap at `fps` and the reactive rate at 60.
    fn due(s: &Scene, fps: u32) -> Option<Duration> {
        s.due(interval(fps), interval(fps.max(REACTIVE_FPS)))
    }

    #[test]
    fn static_and_idle_reactive_scenes_have_no_timer() {
        for next in [Next::Static, Next::OnInput] {
            let mut s = scene(next, false);
            s.render(ms(5));
            assert_eq!(due(&s, 30), None, "{next:?}");
        }
    }

    #[test]
    fn an_animated_scene_waits_for_its_time_but_never_beats_the_frame_rate() {
        let mut s = scene(Next::At(ms(1010)), false);
        s.render(ms(1000));
        // 15 fps: 66.6 ms between frames, so the effect's 10 ms is too soon.
        assert_eq!(due(&s, 15), Some(ms(1000) + interval(15)));
        // 60 fps: 16.6 ms, still later than 10 ms.
        assert_eq!(due(&s, 60), Some(ms(1000) + interval(60)));

        let mut s = scene(Next::At(ms(1500)), false);
        s.render(ms(1000));
        assert_eq!(due(&s, 30), Some(ms(1500)), "a later time is kept");
    }

    #[test]
    fn a_scene_that_never_rendered_is_due_now() {
        let mut s = scene(Next::OnInput, true);
        s.push_input(press(ms(1)));
        assert_eq!(due(&s, 30), Some(Duration::ZERO));
    }

    #[test]
    fn key_events_make_a_reactive_scene_due_at_the_next_reactive_slot() {
        let mut s = scene(Next::OnInput, true);
        s.render(ms(100));
        assert_eq!(due(&s, 30), None);
        s.push_input(press(ms(120)));
        assert_eq!(
            due(&s, 30),
            Some(ms(100) + interval(60)),
            "not the 30 fps one"
        );
        // Rendering takes the events.
        s.render(ms(140));
        assert_eq!(due(&s, 30), None);
    }

    #[test]
    fn the_earlier_of_the_timer_and_waiting_input_wins() {
        let mut s = scene(Next::At(ms(900)), true);
        s.render(ms(100));
        s.push_input(press(ms(110)));
        assert_eq!(due(&s, 30), Some(ms(100) + interval(60)));
    }

    #[test]
    fn scenes_that_ignore_keys_keep_none() {
        let mut s = scene(Next::Static, false);
        s.render(ms(1));
        s.push_input(press(ms(2)));
        assert_eq!(due(&s, 30), None);
        assert!(s.input.is_empty());
    }

    #[test]
    fn a_reactive_animation_runs_at_60_fps_under_a_low_cap() {
        let (mut s, _) = scripted_reactive(Next::At(ms(1001)), true, true);
        s.render(ms(1000));
        assert_eq!(due(&s, 15), Some(ms(1000) + interval(60)));
        // The cap above 60 is not lowered.
        assert_eq!(due(&s, 120), Some(ms(1000) + interval(120)));

        // A wave still asks for frames but no reactive layer animates: the cap.
        let (mut s, _) = scripted_reactive(Next::At(ms(1001)), true, false);
        s.render(ms(1000));
        assert_eq!(due(&s, 15), Some(ms(1000) + interval(15)));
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
