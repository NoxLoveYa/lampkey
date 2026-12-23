//! What every scene must do, over `Scene::ALL` (no exception list): the harness here, with the checks of the
//! flash limit, of the key presses, of the controls, and of the shipped presets with the bench in the files beside.

mod controls;
mod dials;
mod flashes;
mod golden;
mod presets;
mod presses;

use std::{
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use led_core::{
    Direction, EffectSpec, KeyEvent, KeyState, Layer, Layout, LayoutVariant, Rgb, Scene,
};

use super::build;
use crate::{
    Compositor, Effect, FrameCtx, KeyGrid, Next, Params, Rgba,
    testing::{board_60, light, ms},
};

/// One 60 fps frame.
const FRAME: Duration = Duration::from_micros(16_667);
const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Right,
    Direction::Up,
    Direction::Down,
];

fn empty_board() -> Layout {
    Layout {
        id: "empty".into(),
        name: "Empty".into(),
        model: "Empty".into(),
        variant: LayoutVariant::Ansi,
        verified: false,
        keys: Vec::new(),
        size: [0.0, 0.0],
    }
}

fn scene_with(scene: Scene, colors: Vec<Rgb>, speed: f32) -> Box<dyn Effect> {
    build(scene, Params::new(colors, speed, Direction::Right))
}

fn scene(scene: Scene) -> Box<dyn Effect> {
    scene_with(scene, scene.default_colors(), 1.0)
}

fn reactive() -> Vec<Scene> {
    let all = Scene::ALL.iter().copied();
    all.filter(|s| s.needs_input()).collect()
}

/// A whole stack as one effect: what reaches the keyboard, behind the flash limiter.
struct Stack(Compositor);

impl Effect for Stack {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let (frame, next) = self.0.render(ctx);
        for (px, &color) in out.iter_mut().zip(frame.iter()) {
            *px = Rgba::opaque(color);
        }
        next
    }

    fn needs_input(&self) -> bool {
        self.0.needs_input()
    }
}

/// A profile with `scene` as its one layer.
fn on_keyboard(
    scene: Scene,
    colors: Vec<Rgb>,
    speed: f32,
    direction: Direction,
) -> Box<dyn Effect> {
    let effect = EffectSpec::Scene {
        scene,
        colors,
        speed,
        direction,
        settings: Default::default(),
    };
    stack(&[Layer::new(effect)])
}

/// A profile of `layers`, the top one first.
fn stack(layers: &[Layer]) -> Box<dyn Effect> {
    Box::new(Stack(Compositor::new(layers)))
}

/// One effect instance driven like the engine does it.
struct Run {
    effect: Box<dyn Effect>,
    layout: Layout,
    grid: KeyGrid,
    t: Duration,
}

impl Run {
    fn new(effect: Box<dyn Effect>, layout: Layout) -> Self {
        let grid = KeyGrid::from_layout(&layout);
        Self {
            effect,
            layout,
            grid,
            t: Duration::ZERO,
        }
    }

    /// Renders `dt` after the last frame, with these slots going down or up.
    fn play(&mut self, dt: Duration, strokes: &[(usize, KeyState)]) -> (Vec<Rgba>, Next) {
        self.t += dt;
        let input: Vec<KeyEvent> = strokes
            .iter()
            .filter_map(|&(slot, state)| {
                let key = self.layout.keys.get(slot)?.id;
                Some(KeyEvent {
                    key,
                    state,
                    t: self.t,
                })
            })
            .collect();
        let mut out = vec![Rgba::CLEAR; self.grid.len()];
        let next = self
            .effect
            .render(&self.grid.ctx(self.t, dt, &input), &mut out);
        (out, next)
    }

    /// [`play`](Self::play) with the keys of `slots` all going `state`.
    fn frame(&mut self, dt: Duration, slots: &[usize], state: KeyState) -> (Vec<Rgba>, Next) {
        let strokes: Vec<_> = slots.iter().map(|&slot| (slot, state)).collect();
        self.play(dt, &strokes)
    }

    fn idle(&mut self, dt: Duration) -> (Vec<Rgba>, Next) {
        self.play(dt, &[])
    }
}

/// `check` for every item, on as many threads as there are cores; all it reports.
fn in_parallel<T: Sync>(items: &[T], check: impl Fn(&T) -> Vec<String> + Sync) -> Vec<String> {
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    thread::scope(|threads| {
        for _ in 0..thread::available_parallelism().map_or(4, |n| n.get()) {
            threads.spawn(|| {
                while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let report = check(item);
                    found.lock().unwrap().extend(report);
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap();
    found.sort();
    found
}

fn lit(out: &[Rgba]) -> bool {
    out.iter().any(|px| light(*px) > 0.02)
}

#[test]
fn a_scene_reports_whether_it_reads_input() {
    for &s in Scene::ALL {
        assert_eq!(scene(s).needs_input(), s.needs_input(), "{s:?}");
    }
}

/// Drives `effect` on `layout` through every key at once and one by one, long frames and a jump of days.
fn survive(effect: Box<dyn Effect>, layout: &Layout) {
    let keys: Vec<usize> = (0..layout.keys.len()).collect();
    let mut run = Run::new(effect, layout.clone());
    run.idle(Duration::ZERO);
    run.frame(Duration::ZERO, &keys, KeyState::Down);
    run.frame(Duration::from_secs(10), &[], KeyState::Down);
    run.frame(Duration::ZERO, &keys, KeyState::Up);
    for &key in &keys {
        run.frame(FRAME, &[key], KeyState::Down);
        run.frame(ms(1), &[key], KeyState::Up);
    }
    run.frame(Duration::from_secs(10), &[], KeyState::Down);
    // Days later.
    run.frame(Duration::from_secs(1_000_000), &keys, KeyState::Down);
    run.idle(FRAME);
}

#[test]
fn survives_odd_boards_colors_speeds_and_frame_times() {
    let many: Vec<Rgb> = (0..16)
        .map(|i| Rgb::new(i * 16, 255 - i * 16, 90))
        .collect();
    for &s in Scene::ALL {
        for colors in [vec![Rgb::WHITE], many.clone()] {
            for speed in [0.1, 4.0] {
                for layout in [
                    board_60(),
                    Layout::generic_grid(6, 21),
                    Layout::generic_grid(1, 1),
                    empty_board(),
                ] {
                    for direction in DIRECTIONS {
                        let effect = build(s, Params::new(colors.clone(), speed, direction));
                        survive(effect, &layout);
                    }
                }
            }
        }
    }
}

#[test]
fn the_same_calls_give_the_same_frames() {
    for &s in Scene::ALL {
        let frames = || {
            let mut run = Run::new(scene(s), board_60());
            let keys = run.grid.len();
            (0..240)
                .map(|i| match i % 40 {
                    3 => run.frame(FRAME, &[(i / 7) % keys], KeyState::Down).0,
                    9 => run.frame(FRAME, &[(i / 7) % keys], KeyState::Up).0,
                    _ => run.idle(FRAME).0,
                })
                .collect::<Vec<_>>()
        };
        assert!(frames() == frames(), "{s:?}");
    }
}

#[test]
fn lights_the_board_with_one_two_and_six_colors() {
    let six = led_core::effect::rainbow_palette();
    for &s in Scene::ALL {
        for colors in [vec![six[0]], six[..2].to_vec(), six.clone()] {
            let n = colors.len();
            let mut run = Run::new(scene_with(s, colors, 1.0), board_60());
            let (first, _) = run.idle(Duration::ZERO);
            if s.needs_input() {
                assert!(!lit(&first), "{s:?}: dark before a press");
                run.frame(FRAME, &[30], KeyState::Down);
            }
            let mut seen = false;
            for _ in 0..600 {
                let (out, _) = run.idle(FRAME);
                seen |= lit(&out);
                if s.covers() {
                    assert!(out.iter().all(|px| px.a == 255), "{s:?} says it covers");
                }
            }
            assert!(seen, "{s:?} with {n} colors stays black");
        }
    }
}

#[test]
fn a_reactive_scene_goes_dark_and_sleeps() {
    for s in reactive() {
        for speed in [0.1, 1.0, 4.0] {
            let mut run = Run::new(scene_with(s, s.default_colors(), speed), board_60());
            let (out, next) = run.idle(Duration::ZERO);
            assert!(out.iter().all(|px| px.a == 0), "{s:?}: transparent at rest");
            assert_eq!(next, Next::OnInput, "{s:?}");
            let keys: Vec<usize> = (0..run.grid.len()).collect();
            run.frame(FRAME, &keys, KeyState::Down);
            run.frame(FRAME, &keys, KeyState::Up);
            // 30 s of scene time at most, in frames no longer than the engine's: a simulation caps its steps.
            let step = ms(33);
            let limit = (30.0 / speed / step.as_secs_f32()) as usize;
            let asleep = (0..limit).any(|_| {
                let (out, next) = run.idle(step);
                next == Next::OnInput && out.iter().all(|px| px.a == 0)
            });
            assert!(asleep, "{s:?} at speed {speed} is still busy after 30 s");
            // And it stays there.
            let (out, next) = run.idle(Duration::from_secs(60));
            assert!(out.iter().all(|px| px.a == 0));
            assert_eq!(next, Next::OnInput);
        }
    }
}
