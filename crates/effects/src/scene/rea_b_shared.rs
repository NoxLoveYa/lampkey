//! What the "space and energy" scenes share: the presses they still draw (with how crowded the typing was),
//! and a canvas that adds up points and streaks of light per key.

use std::time::Duration;

use led_core::{KeyState, Rgb};

use super::{
    noise::hash,
    space::{key_pos, positions},
    tone::{alpha, smoothstep},
};
use crate::{FrameCtx, Next, Rgba, builtin::next_frame};

/// Presses closer together than this make each other smaller.
const CROWD: Duration = Duration::from_millis(500);
/// Light below this is left out: LEDs show near-black as a dirty colour.
const DARK: f32 = 0.025;

/// A key flashes when it goes from below `DIM` to above `BRIGHT`; it may do so `FLASHES` times in a `WINDOW`.
const DIM: f32 = 0.15;
const BRIGHT: f32 = 0.38;
const FLASHES: usize = 3;
const WINDOW: Duration = Duration::from_secs(1);

/// The key events of this frame, on the board in key units. The position is the LED nearest to the middle of
/// the key, so a point of light drawn there always lands on one.
pub(crate) fn events<'a>(
    ctx: &'a FrameCtx<'a>,
) -> impl Iterator<Item = ([f32; 2], KeyState, Duration)> + 'a {
    ctx.input.iter().filter_map(|ev| {
        let middle = key_pos(ctx, ev.key)?;
        let pos = ctx
            .keys
            .iter()
            .zip(positions(ctx))
            .filter(|(k, _)| k.base() == ev.key.base())
            .map(|(_, pos)| pos)
            .min_by(|&a, &b| distance(a, middle).total_cmp(&distance(b, middle)))?;
        Some((pos, ev.state, ev.t))
    })
}

pub(crate) fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(crate) fn mix(a: [f32; 2], b: [f32; 2], f: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
}

/// Seconds of scene time from `then` to `now`.
fn since(now: Duration, then: Duration, speed: f32) -> f32 {
    now.saturating_sub(then).as_secs_f32() * speed
}

/// One press a scene still draws.
pub(crate) struct Touch {
    /// Key units.
    pub pos: [f32; 2],
    /// The press before, when its light was still there.
    pub from: Option<[f32; 2]>,
    /// 1 for a lone press, smaller in fast typing: how much of the board it may take.
    pub room: f32,
    /// Counts the presses: picks a colour or a side in turn.
    pub order: u32,
    at: Duration,
    released: Option<Duration>,
}

/// Seconds of scene time in the life of a [`Touch`].
#[derive(Clone, Copy)]
pub(crate) struct Times {
    pub age: f32,
    /// How long the key was down, or has been until now.
    pub held: f32,
    /// Since the release; `None` while held.
    pub gone: Option<f32>,
}

impl Touch {
    pub(crate) fn times(&self, now: Duration, speed: f32) -> Times {
        Times {
            age: since(now, self.at, speed),
            held: since(self.released.unwrap_or(now), self.at, speed),
            gone: self.released.map(|r| since(now, r, speed)),
        }
    }

    /// A random value of this press, `0.0..1.0`, another for each `n`.
    pub(crate) fn random(&self, n: i64) -> f32 {
        let spot = (self.pos[0] * 64.0 + self.pos[1] * 8192.0) as i64;
        hash(self.at.as_micros() as i64, spot, n)
    }
}

/// A bounded list of presses, oldest first. [`Touches::retain`] forgets each one when its light is gone.
pub(crate) struct Touches {
    list: Vec<Touch>,
    cap: usize,
    count: u32,
}

impl Touches {
    /// At most `cap` presses (one at least); a new one beyond that drops the oldest.
    pub(crate) fn new(cap: usize) -> Self {
        Self {
            list: Vec::with_capacity(cap),
            cap,
            count: 0,
        }
    }

    pub(crate) fn take(&mut self, ctx: &FrameCtx) {
        for (pos, state, t) in events(ctx) {
            match state {
                KeyState::Down => {
                    let near = |p: &&Touch| t.saturating_sub(p.at) < CROWD;
                    let crowd = self.list.iter().filter(near).count();
                    let from = self.list.last().map(|p| p.pos);
                    if self.list.len() >= self.cap {
                        self.list.remove(0);
                    }
                    self.list.push(Touch {
                        pos,
                        from,
                        room: 1.0 / (1.0 + 0.2 * crowd as f32),
                        order: self.count,
                        at: t,
                        released: None,
                    });
                    self.count = self.count.wrapping_add(1);
                }
                KeyState::Up => {
                    let down = |p: &&mut Touch| p.pos == pos && p.released.is_none();
                    if let Some(touch) = self.list.iter_mut().rev().find(down) {
                        touch.released = Some(t);
                    }
                }
            }
        }
    }

    /// Keeps the held ones and those whose times pass `keep`.
    pub(crate) fn retain(&mut self, now: Duration, speed: f32, keep: impl Fn(Times) -> bool) {
        self.list.retain(|p| {
            let times = p.times(now, speed);
            times.gone.is_none() || keep(times)
        });
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &Touch> {
        self.list.iter()
    }

    /// The next frame while there is something to draw, else a rest until a key event.
    pub(crate) fn next(&self, now: Duration) -> Next {
        if self.list.is_empty() {
            Next::OnInput
        } else {
            next_frame(now)
        }
    }
}

/// The light collected at one key.
struct Spot {
    pos: [f32; 2],
    /// Colours times their weight, and the weights. The weight is the level squared: the stronger light keeps its
    /// own colour, two far apart on the wheel do not mix to grey.
    rgb: [f32; 3],
    sum: f32,
    /// What is left to full light: levels add up like in a screen blend, never past 1.
    rest: f32,
    /// How far black hides the layer below, `0.0..=1.0`.
    veil: f32,
}

impl Spot {
    fn add(&mut self, level: f32, color: Rgb) {
        let level = level.clamp(0.0, 1.0);
        let weight = level * level;
        self.sum += weight;
        self.rest *= 1.0 - level;
        for (sum, c) in self.rgb.iter_mut().zip([color.r, color.g, color.b]) {
            *sum += f32::from(c) * weight;
        }
    }
}

/// Keeps one key from strobing: whatever the scenes draw, and however the presses fall together, it goes from
/// dark to bright at most [`FLASHES`] times in [`WINDOW`]. Its own press always shows.
#[derive(Clone, Default)]
struct Limiter {
    bright: bool,
    pressed: bool,
    /// When it last turned bright, oldest first.
    rises: [Option<Duration>; FLASHES],
}

impl Limiter {
    /// The level the key may have now.
    fn limit(&mut self, level: f32, now: Duration) -> f32 {
        let pressed = std::mem::take(&mut self.pressed);
        if level < DIM {
            self.bright = false;
        } else if level > BRIGHT && !self.bright {
            let spent = self.rises[0].is_some_and(|t| now.saturating_sub(t) < WINDOW);
            if spent && !pressed {
                return BRIGHT;
            }
            self.bright = true;
            self.rises.rotate_left(1);
            self.rises[FLASHES - 1] = Some(now);
        }
        level
    }
}

/// A frame to draw light on.
pub(crate) struct Canvas {
    spots: Vec<Spot>,
    /// One per spot, kept from frame to frame.
    limiters: Vec<Limiter>,
    now: Duration,
}

impl Canvas {
    pub(crate) fn new() -> Self {
        Self {
            spots: Vec::new(),
            limiters: Vec::new(),
            now: Duration::ZERO,
        }
    }

    /// Starts a dark frame.
    pub(crate) fn begin(&mut self, ctx: &FrameCtx) {
        self.now = ctx.t;
        self.spots.clear();
        self.spots.extend(positions(ctx).map(|pos| Spot {
            pos,
            rgb: [0.0; 3],
            sum: 0.0,
            rest: 1.0,
            veil: 0.0,
        }));
        self.limiters
            .resize_with(self.spots.len(), Limiter::default);
        for (pos, state, _) in events(ctx) {
            for (spot, limiter) in self.spots.iter().zip(&mut self.limiters) {
                limiter.pressed |= state == KeyState::Down && spot.pos == pos;
            }
        }
    }

    /// A round soft point: `level` at `at`, 0 at `radius`.
    pub(crate) fn dot(&mut self, at: [f32; 2], radius: f32, level: f32, color: Rgb) {
        self.streak(at, at, radius, [level, level], color);
    }

    /// A soft line of half width `radius`, its level running from `levels[0]` at `from` to `levels[1]` at `to`.
    pub(crate) fn streak(
        &mut self,
        from: [f32; 2],
        to: [f32; 2],
        radius: f32,
        levels: [f32; 2],
        color: Rgb,
    ) {
        if levels[0].max(levels[1]) <= DARK || radius <= 0.0 {
            return;
        }
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let len2 = dx * dx + dy * dy;
        let (left, right) = (from[0].min(to[0]) - radius, from[0].max(to[0]) + radius);
        let (top, bottom) = (from[1].min(to[1]) - radius, from[1].max(to[1]) + radius);
        for spot in &mut self.spots {
            let [x, y] = spot.pos;
            if x <= left || x >= right || y <= top || y >= bottom {
                continue;
            }
            let f = if len2 > 1e-6 {
                (((x - from[0]) * dx + (y - from[1]) * dy) / len2).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let (ex, ey) = (x - from[0] - dx * f, y - from[1] - dy * f);
            let d2 = (ex * ex + ey * ey) / (radius * radius);
            if d2 < 1.0 {
                let level = levels[0] + (levels[1] - levels[0]) * f;
                spot.add(level * (1.0 - d2) * (1.0 - d2), color);
            }
        }
    }

    /// A thin line, one key wide without gaps: in each column (or row, for a steep one) the nearest key.
    pub(crate) fn wire(&mut self, from: [f32; 2], to: [f32; 2], levels: [f32; 2], color: Rgb) {
        if levels[0].max(levels[1]) <= DARK {
            return;
        }
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let steep = dy.abs() > dx.abs();
        let run = if steep { dy } else { dx };
        if run.abs() < 0.05 {
            return;
        }
        for spot in &mut self.spots {
            let [x, y] = [spot.pos[0] - from[0], spot.pos[1] - from[1]];
            let f = if steep { y / run } else { x / run };
            if !(0.0..=1.0).contains(&f) {
                continue;
            }
            // Rows are one key apart, but in a row some keys are wider: a steep line reaches a little further.
            let near = if steep {
                smoothstep(0.75, 0.5, (x - f * dx).abs())
            } else {
                smoothstep(0.6, 0.42, (y - f * dy).abs())
            };
            spot.add(near * (levels[0] + (levels[1] - levels[0]) * f), color);
        }
    }

    /// Light from a function of the key's position: its level and colour, or `None` for dark.
    pub(crate) fn paint(&mut self, mut light: impl FnMut([f32; 2]) -> Option<(f32, Rgb)>) {
        for spot in &mut self.spots {
            if let Some((level, color)) = light(spot.pos) {
                spot.add(level, color);
            }
        }
    }

    /// Hides the layers below behind black, by a function of the key's position.
    pub(crate) fn veil(&mut self, mut cover: impl FnMut([f32; 2]) -> f32) {
        for spot in &mut self.spots {
            spot.veil = spot.veil.max(cover(spot.pos).clamp(0.0, 1.0));
        }
    }

    pub(crate) fn show(&mut self, out: &mut [Rgba]) {
        for ((px, spot), limiter) in out.iter_mut().zip(&self.spots).zip(&mut self.limiters) {
            let level = limiter.limit(1.0 - spot.rest, self.now);
            let level = if level > DARK { level } else { 0.0 };
            let cover = level.max(spot.veil);
            let a = alpha(cover);
            if a > 0 {
                // The colour is laid over with `cover`, so what the veil adds must be taken out of it.
                let scale = level / cover / spot.sum.max(1e-9);
                let ch = |c: f32| (c * scale).round() as u8;
                *px = Rgba::new(
                    Rgb::new(ch(spot.rgb[0]), ch(spot.rgb[1]), ch(spot.rgb[2])),
                    a,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use led_core::{Direction, KeyEvent, Layout, Scene};

    use super::*;
    use crate::{
        KeyGrid,
        scene::build,
        testing::{bar_grid, down, grid, ms, named, up},
    };

    /// The scenes of this group.
    const SCENES: [Scene; 12] = [
        Scene::Supernova,
        Scene::GravityWell,
        Scene::Constellation,
        Scene::Warp,
        Scene::MeteorStrike,
        Scene::Fireworks,
        Scene::Sparks,
        Scene::Lightning,
        Scene::Shockwave,
        Scene::Portal,
        Scene::Dominoes,
        Scene::Echo,
    ];

    fn board_60() -> KeyGrid {
        KeyGrid::from_layout(
            &Layout::from_json(include_str!(
                "../../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
            ))
            .unwrap(),
        )
    }

    fn light(px: Rgba) -> f32 {
        let [r, g, b] = [px.rgb.r, px.rgb.g, px.rgb.b].map(f32::from);
        (0.2126 * r + 0.7152 * g + 0.0722 * b) * f32::from(px.a) / (255.0 * 255.0)
    }

    #[test]
    fn touches_keep_the_last_key_the_room_and_the_release() {
        let g = grid(1, 4);
        let mut touches = Touches::new(2);
        let events = [
            down(0, ms(0)),
            up(0, ms(50)),
            down(2, ms(100)),
            down(3, ms(2000)),
            up(3, ms(2500)),
        ];
        touches.take(&g.ctx(ms(3000), ms(0), &events));
        let kept: Vec<_> = touches.iter().collect();
        assert_eq!(kept.len(), 2, "the cap drops the oldest");
        assert_eq!((kept[0].pos, kept[0].from), ([2.5, 0.5], Some([0.5, 0.5])));
        assert!(kept[0].room < 1.0 && kept[1].room == 1.0);
        assert_eq!((kept[0].order, kept[1].order), (1, 2));
        let times = kept[1].times(ms(3000), 2.0);
        assert_eq!((times.age, times.held, times.gone), (2.0, 1.0, Some(1.0)));
        assert_eq!(kept[0].times(ms(3000), 1.0).gone, None);
        // The held one stays however strict the test, and the scene goes on.
        touches.retain(ms(3000), 1.0, |_| false);
        assert_eq!(touches.iter().count(), 1);
        assert_ne!(touches.next(ms(3000)), Next::OnInput);
    }

    #[test]
    fn an_event_lands_on_an_led_of_its_key() {
        let g = bar_grid(true);
        let input = [named(led_core::KeyId::Space, KeyState::Down, ms(0))];
        let ctx = g.ctx(ms(0), ms(0), &input);
        assert_eq!(events(&ctx).next().unwrap().0, [2.5, 1.5]);
    }

    #[test]
    fn the_canvas_adds_light_and_hides_what_is_below() {
        let g = grid(1, 4);
        let mut canvas = Canvas::new();
        canvas.begin(&g.ctx(ms(0), ms(0), &[]));
        canvas.streak([0.5, 0.5], [2.5, 0.5], 1.0, [0.0, 1.0], Rgb::WHITE);
        canvas.veil(|[x, _]| if x > 3.0 { 1.0 } else { 0.0 });
        let mut out = vec![Rgba::CLEAR; 4];
        canvas.show(&mut out);
        assert_eq!(out[0], Rgba::CLEAR);
        assert_eq!(out[1], Rgba::new(Rgb::WHITE, 128));
        assert_eq!(out[2], Rgba::opaque(Rgb::WHITE));
        assert_eq!(out[3], Rgba::opaque(Rgb::BLACK));
    }

    #[test]
    fn a_fourth_flash_in_a_second_stays_dim_unless_the_key_is_pressed() {
        let mut limiter = Limiter::default();
        let mut flash = |at: u64, pressed: bool| {
            limiter.pressed = pressed;
            let level = limiter.limit(1.0, ms(at));
            limiter.limit(0.0, ms(at + 50));
            level
        };
        assert_eq!([0, 200, 400].map(|t| flash(t, false)), [1.0; 3]);
        assert_eq!(flash(600, false), BRIGHT);
        assert_eq!(flash(800, true), 1.0);
        // The first two are more than a second ago, the press counts.
        assert_eq!(flash(1100, false), BRIGHT);
        assert_eq!(flash(1201, false), 1.0);
    }

    #[test]
    fn a_pressed_key_answers_in_the_same_frame() {
        let g = board_60();
        for scene in SCENES {
            for (slot, &key) in g.ctx(ms(0), ms(0), &[]).keys.iter().enumerate() {
                let mut effect = build(scene, vec![Rgb::WHITE], 1.0, Direction::Right);
                let input = [named(key.base(), KeyState::Down, ms(500))];
                let mut out = vec![Rgba::CLEAR; g.len()];
                effect.render(&g.ctx(ms(500), ms(16), &input), &mut out);
                let ctx = g.ctx(ms(0), ms(0), &[]);
                let level = out
                    .iter()
                    .zip(ctx.keys)
                    .filter(|(_, k)| k.base() == key.base())
                    .map(|(px, _)| light(*px))
                    .fold(0.0, f32::max);
                assert!(level > 0.4, "{scene:?}: key {slot} is at {level}");
            }
        }
    }

    /// Ten presses a second in white, the worst case: the board keeps its dark keys, and no key flashes more
    /// than 3 times a second, its own presses aside. A held key is held to the same limit.
    #[test]
    fn typing_and_holding_stay_readable_and_never_strobe() {
        const FPS: usize = 60;
        let g = board_60();
        // A stride picks the order of the keys: across the board, or row by row.
        let typing = |stride: usize| -> Vec<(usize, usize, KeyState)> {
            (0..30)
                .flat_map(|i| {
                    let slot = (i * stride + 5) % 60;
                    [
                        (i * 6, slot, KeyState::Down),
                        (i * 6 + 4, slot, KeyState::Up),
                    ]
                })
                .collect()
        };
        let scripts = [
            ("typing across", typing(23)),
            ("typing in rows", typing(7)),
            ("typing far apart", typing(37)),
            ("holding", vec![(0, 32, KeyState::Down)]),
        ];
        for scene in SCENES {
            for (gesture, script) in &scripts {
                let mut effect = build(scene, vec![Rgb::WHITE], 1.0, Direction::Right);
                let mut bright = vec![false; g.len()];
                let mut rises = vec![Vec::new(); g.len()];
                let mut dark = 0.0;
                for frame in 0..180 {
                    let t = ms(16) * frame as u32;
                    let keys = g.ctx(t, ms(16), &[]).keys;
                    let input: Vec<KeyEvent> = script
                        .iter()
                        .filter(|e| e.0 == frame)
                        .map(|e| named(keys[e.1].base(), e.2, t))
                        .collect();
                    let mut out = vec![Rgba::CLEAR; g.len()];
                    effect.render(&g.ctx(t, ms(16), &input), &mut out);
                    for (i, px) in out.iter().enumerate() {
                        let level = light(*px);
                        if !bright[i] && level > 0.4 {
                            bright[i] = true;
                            rises[i].push(frame);
                            let recent = rises[i].iter().filter(|&&f| frame - f < FPS).count();
                            let own = script.iter().filter(|e| {
                                e.1 == i
                                    && e.2 == KeyState::Down
                                    && e.0 <= frame
                                    && frame - e.0 < FPS
                            });
                            assert!(
                                recent <= 3 + own.count(),
                                "{scene:?}, {gesture}: key {i} flashes at frame {frame}"
                            );
                        } else if bright[i] && level < 0.15 {
                            bright[i] = false;
                        }
                    }
                    if frame >= 60 {
                        let n = out.iter().filter(|px| light(**px) < 0.08).count();
                        dark += n as f32 / g.len() as f32 / 120.0;
                    }
                }
                assert!(
                    dark > 0.35,
                    "{scene:?}, {gesture}: only {dark} of the board is dark"
                );
            }
        }
    }
}
