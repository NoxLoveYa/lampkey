//! Reactive: every key you press becomes a star, and a thin line runs to it from the star before. The last few
//! make a figure; stop typing and it goes out star by star.

use led_core::{KeyState, Rgb, dial::constellation};

use super::super::{
    canvas::Canvas,
    space::{distance, events, mix},
    tone::gradient,
    touches::make_room,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, builtin::next_frame};

/// Seconds at speed 1.0: how long a finished figure stands, and between its stars going out.
const REST: f32 = 2.6;
const ONE_BY_ONE: f32 = 0.22;
/// Levels per second a star loses once it goes out.
const FADE: f32 = 2.2;
/// Key units per second a line grows, and the light that runs back along the lines from a held key.
const DRAW: f32 = 40.0;
const PULSE: f32 = 9.0;
/// Seconds of rest before a light walks the finished figure, and its key units per second.
const PAUSE: f32 = 0.5;
const WALK: f32 = 15.0;
/// Key units between two of the lights of a held key.
const PULSE_GAP: f32 = 7.0;
/// Stars kept beside those of the figure: they are going out.
const GOING_OUT: usize = 13;

struct Star {
    pos: [f32; 2],
    /// Scene seconds since the press.
    age: f32,
    /// Scene seconds it has been held, `None` once released.
    held: Option<f32>,
    /// 1 until it goes out, then down to 0.
    level: f32,
    leaving: bool,
    /// A line runs here from the star before.
    linked: bool,
    color: Rgb,
}

pub(crate) struct Constellation {
    colors: Vec<Rgb>,
    speed: f32,
    /// Stars in one figure: a new one lets go of the oldest.
    figure: usize,
    /// How bright a line is next to its stars.
    line: f32,
    /// Whether a light walks the finished figure.
    walk: bool,
    /// Seconds it stands.
    rest: f32,
    /// Oldest first.
    stars: Vec<Star>,
    /// Scene seconds since a key last went down, was held or came up.
    idle: f32,
    count: usize,
    canvas: Canvas,
}

impl Constellation {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        let figure = dials.get(&constellation::FIGURE) as usize;
        Self {
            colors,
            speed,
            figure,
            line: dials.part(&constellation::LINE),
            walk: dials.get(&constellation::WALK) == 0.0,
            rest: REST * dials.part(&constellation::STAY),
            stars: Vec::with_capacity(figure + GOING_OUT),
            idle: 0.0,
            count: 0,
            canvas: Canvas::new(),
        }
    }

    fn advance(&mut self, ctx: &FrameCtx) {
        let dt = ctx.dt.as_secs_f32() * self.speed;
        self.idle += dt;
        for star in &mut self.stars {
            star.age += dt;
            if let Some(held) = &mut star.held {
                *held += dt;
                self.idle = 0.0;
            }
            if star.leaving {
                star.level -= dt * FADE;
            }
        }
        for (ev, pos) in events(ctx) {
            self.idle = 0.0;
            match ev.state {
                KeyState::Down => self.add(pos),
                KeyState::Up => {
                    for star in self.stars.iter_mut().filter(|s| s.pos == pos) {
                        star.held = None;
                    }
                }
            }
        }
        let len = self.stars.len();
        for (i, star) in self.stars.iter_mut().enumerate() {
            let newer = len - 1 - i;
            let turn = self.figure.saturating_sub(newer + 1) as f32;
            // A held star stays, however many come after it.
            let done = newer >= self.figure || self.idle > self.rest + turn * ONE_BY_ONE;
            star.leaving |= star.held.is_none() && done;
        }
        self.stars.retain(|s| s.level > 0.0);
    }

    fn add(&mut self, pos: [f32; 2]) {
        // A key is down once: a second press without a release lets go of the first.
        for star in self.stars.iter_mut().filter(|s| s.pos == pos) {
            star.held = None;
        }
        // The same key again is the same star, lit anew.
        if let Some(last) = self.stars.last_mut().filter(|s| s.pos == pos && !s.leaving) {
            (last.age, last.held) = (0.0, Some(0.0));
            return;
        }
        let linked = self.stars.last().is_some_and(|s| !s.leaving);
        // Neighbours in the figure differ: the colours take turns, but the last one is kept for the lines.
        let own = self.colors.len().saturating_sub(1).max(1);
        let color = self.colors.get(self.count % own);
        self.count = (self.count + 1) % own;
        make_room(&mut self.stars, self.figure + GOING_OUT, |s| {
            s.held.is_some()
        });
        self.stars.push(Star {
            pos,
            age: 0.0,
            held: Some(0.0),
            level: 1.0,
            leaving: false,
            linked,
            color: color.copied().unwrap_or(Rgb::BLACK),
        });
    }

    fn draw_lines(&mut self) {
        // From the newest back: `walked` is the length of line between a star and the held key.
        let holding = self.stars.last().and_then(|s| s.held).unwrap_or(0.0);
        let mut walked = 0.0;
        let line = gradient::open(&self.colors, 1.0);
        for pair in self.stars.windows(2).rev() {
            let [a, b] = pair else { continue };
            if !b.linked {
                break;
            }
            let len = distance(a.pos, b.pos).max(0.1);
            let level = a.level.min(b.level);
            // Drawn from the old star to the new one, a bright point at its tip.
            let drawn = (b.age * DRAW / len.max(1.0)).min(1.0);
            let tip = mix(a.pos, b.pos, drawn);
            // From star to star, but not over them: they keep their own colour.
            let gap = (0.55 / len).min(0.5);
            let (from, to) = (
                mix(a.pos, b.pos, gap),
                mix(a.pos, b.pos, drawn.min(1.0 - gap)),
            );
            if drawn > gap {
                self.canvas
                    .wire(from, to, [self.line * level, self.line * level], line);
            }
            // A diagonal step to a neighbour has no key on its way: the two beside it glow instead.
            if len < 2.3 && (a.pos[1] - b.pos[1]).abs() > 0.5 {
                self.canvas.dot(
                    mix(a.pos, b.pos, 0.5),
                    1.0,
                    1.7 * self.line * level * drawn,
                    line,
                );
            }
            let fresh = (1.0 - b.age / 0.4).max(0.0);
            self.canvas
                .wire(mix(a.pos, tip, 0.4), tip, [0.0, 0.7 * fresh], b.color);
            // While the last star is held, its light walks back through the figure.
            let gone = holding * PULSE;
            let nth = ((gone - walked) / PULSE_GAP).floor();
            let on = gone - nth * PULSE_GAP - walked;
            if holding > 0.2 && nth >= 0.0 && on < len {
                let spot = mix(b.pos, a.pos, on / len);
                self.canvas.dot(spot, 1.1, 0.6 * level, b.color);
            }
            walked += len;
        }
    }

    /// Once the hands rest, a light walks the figure from the first star to the last: the order it was typed in.
    fn draw_walk(&mut self) {
        let mut left = (self.idle - PAUSE) * WALK;
        if left < 0.0 {
            return;
        }
        let standing = self.stars.iter().position(|s| !s.leaving).unwrap_or(0);
        for pair in self.stars[standing..].windows(2) {
            let [a, b] = pair else { continue };
            let len = distance(a.pos, b.pos).max(0.1);
            if left < len {
                let spot = mix(a.pos, b.pos, left / len);
                self.canvas.dot(spot, 1.15, 0.85 * a.level, b.color);
                return;
            }
            left -= len;
        }
    }

    fn draw_stars(&mut self) {
        for star in &self.stars {
            // A slow twinkle, each at its own pace.
            let own = star.pos[0] * 1.7 + star.pos[1] * 2.9;
            let twinkle = 0.84 + 0.12 * (star.age * (2.0 + own % 1.3) + own).sin();
            let level = star.level * star.level;
            self.canvas.dot(star.pos, 0.98, twinkle * level, star.color);
            // Four rays: a glint when it is born, and longer ones the longer it is held.
            let born = 0.55 * (1.0 - star.age / 0.3).max(0.0);
            let held = star.held.map_or(0.0, |h| 0.6 * (1.0 - (-h / 0.8).exp()));
            let (ray, size) = (born.max(held) * level, 1.3 + 1.6 * held);
            let [x, y] = star.pos;
            for [dx, dy] in [[size, 0.0], [-size, 0.0], [0.0, size], [0.0, -size]] {
                self.canvas
                    .streak(star.pos, [x + dx, y + dy], 0.7, [ray, 0.0], star.color);
            }
        }
    }
}

impl Effect for Constellation {
    /// The last colour draws the lines, the others take turns as stars.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        self.advance(ctx);
        self.canvas.begin(ctx);
        self.draw_lines();
        if self.walk {
            self.draw_walk();
        }
        self.draw_stars();
        self.canvas.show(out);
        if self.stars.is_empty() {
            Next::OnInput
        } else {
            next_frame(ctx.t)
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}
