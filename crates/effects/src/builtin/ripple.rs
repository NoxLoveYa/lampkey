//! Reactive: a ring leaves each pressed key.

use std::time::Duration;

use led_core::{KeyState, Rgb, dial::ripple};

use super::{
    gradient,
    key_light::{KeyLight, alpha},
    timing::next_frame,
};
use crate::{Effect, FrameCtx, Next, Params, Rgba, scene::key_pos};

/// Key units per second the ring grows at speed 1.0.
const RING_SPEED: f32 = 9.0;
/// Of the ring's width, the way from one ring of a press to the next, and the least in key units: dark shows between.
const APART: f32 = 1.3;
const LEAST_APART: f32 = 2.5;
/// The light each ring of a press has less than the one before it.
const WEAKER: f32 = 0.25;
/// Seconds a ring lives at speed 1.0; its coverage fades linearly over that time.
const LIFETIME: f32 = 2.2;
/// More presses than this in one lifetime drop the oldest ring (bounds the work and memory).
const MAX_RINGS: usize = 64;

struct Ring {
    /// Origin in key units.
    origin: [f32; 2],
    started: Duration,
}

pub(crate) struct Ripple {
    colors: Vec<Rgb>,
    speed: f32,
    /// Half the ring's width in key units: coverage falls off linearly to 0 this far from the ring.
    half: f32,
    /// Seconds a ring lives, and seconds from one ring of a press to the next.
    life: f32,
    apart: f32,
    /// Rings per press.
    per_press: u8,
    rings: Vec<Ring>,
    /// The pressed key itself: lit while held, fading after the release, as in `Fade`.
    light: KeyLight,
}

impl Ripple {
    pub(crate) fn new(
        Params {
            colors,
            speed,
            dials,
            ..
        }: Params,
    ) -> Self {
        Self {
            colors,
            speed,
            half: dials.get(&ripple::WIDTH) / 2.0,
            life: LIFETIME * dials.part(&ripple::REACH) / speed,
            apart: (dials.get(&ripple::WIDTH) * APART).max(LEAST_APART) / RING_SPEED / speed,
            per_press: dials.get(&ripple::RINGS) as u8,
            rings: Vec::with_capacity(MAX_RINGS),
            // The fade is shorter the faster it is.
            light: KeyLight::new(speed / dials.part(&ripple::GLOW)),
        }
    }
}

impl Effect for Ripple {
    /// Each press starts one ring at the key's center, the middle of its LEDs under a space bar that has several.
    /// A key at distance `d` (key units, so it is a
    /// circle on any board) from a ring of age `a` is covered by
    /// `max(0, 1 - |d - a * 9 * speed| / 1.4) * max(0, 1 - a * speed / 2.2)`. Rings overlap with
    /// `max`; the pressed key also stays lit while held and fades after, like [`Fade`](super::Fade).
    ///
    /// Color: the list as an open gradient over a ring's life (`a * speed / 2.2`), so a ring is the
    /// first color at the key and the last at the edge of its reach. Where rings overlap, the
    /// strongest one colors the key; the pressed key itself follows its fade, as in `Fade`.
    ///
    /// `Next`: `At` while a ring is in flight or a key is fading, else `OnInput`; a held key alone
    /// needs no timer.
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next {
        let [w, h] = ctx.size;
        let rings = &mut self.rings;
        self.light.apply(ctx);
        for ev in ctx.input.iter().filter(|ev| ev.state == KeyState::Down) {
            let Some(origin) = key_pos(ctx, ev.key) else {
                continue;
            };
            if rings.len() == MAX_RINGS {
                rings.remove(0);
            }
            rings.push(Ring {
                origin,
                started: ev.t,
            });
        }
        let last = f32::from(self.per_press - 1) * self.apart;
        rings.retain(|r| ctx.t.saturating_sub(r.started).as_secs_f32() < self.life + last);
        let fading = self.light.settle(ctx.t);

        for (slot, (px, [x, y])) in out.iter_mut().zip(ctx.centers).enumerate() {
            let (kx, ky) = (x * w, y * h);
            let mut level = self.light.level(slot, ctx.t);
            // Where in the color list the strongest light of this key sits.
            let mut at = self.light.progress(slot, ctx.t);
            for ring in rings.iter() {
                let first = ctx.t.saturating_sub(ring.started).as_secs_f32();
                let d = (kx - ring.origin[0]).hypot(ky - ring.origin[1]);
                for behind in 0..self.per_press {
                    let behind = f32::from(behind);
                    let age = first - behind * self.apart;
                    if !(0.0..self.life).contains(&age) {
                        continue;
                    }
                    let radius = age * RING_SPEED * self.speed;
                    let cover = (1.0 - (d - radius).abs() / self.half).max(0.0)
                        * (1.0 - age / self.life)
                        * (1.0 - behind * WEAKER);
                    if cover > level {
                        level = cover;
                        at = age / self.life;
                    }
                }
            }
            let a = alpha(level);
            if a > 0 {
                *px = Rgba::new(gradient::open(&self.colors, at), a);
            }
        }
        if fading || !rings.is_empty() {
            next_frame(ctx.t)
        } else {
            Next::OnInput
        }
    }

    fn needs_input(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use led_core::KeyId;

    use super::*;
    use crate::{
        KeyGrid,
        testing::{down, grid, ms, params, render, secs, up},
    };

    const CYAN: Rgb = Rgb::new(53, 196, 240);

    /// A 1 x 21 row: key `i` is `i` key units from key 0.
    fn row() -> KeyGrid {
        grid(1, 21)
    }

    fn lit(out: &[Rgba]) -> Vec<usize> {
        (0..out.len()).filter(|&i| out[i].a > 0).collect()
    }

    fn peak(out: &[Rgba]) -> usize {
        (0..out.len()).max_by_key(|&i| out[i].a).unwrap()
    }

    #[test]
    fn idle_draws_nothing_and_sleeps_until_input() {
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        let (out, next) = render(&mut e, &row(), ms(50), &[]);
        assert!(out.iter().all(|px| *px == Rgba::CLEAR));
        assert_eq!(next, Next::OnInput);
        assert!(e.needs_input());
    }

    #[test]
    fn the_ring_is_at_distance_age_times_nine_and_keeps_its_width() {
        let g = row();
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        // Press and release at once; the key's own fade (1.1 s) is the only other light.
        render(&mut e, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        // Age 1.0 s: radius 9; the brightest key is key 9 and keys beyond +-1.4 are dark.
        let (out, next) = render(&mut e, &g, ms(1000), &[]);
        assert_eq!(peak(&out), 9);
        assert_eq!(lit(&out)[1..], [8, 9, 10]);
        assert!(out[9].a > out[8].a && out[9].a > out[10].a);
        // Coverage at the ring: 1 - age / lifetime = 1 - 1/2.2.
        assert_eq!(out[9], Rgba::new(CYAN, alpha(1.0 - 1.0 / 2.2)));
        assert!(matches!(next, Next::At(_)));
        // Later it is farther out: radius 14 at age 14 / 9 s.
        let (out, _) = render(&mut e, &g, secs(14.0 / RING_SPEED), &[]);
        assert_eq!(peak(&out), 14);
    }

    #[test]
    fn the_ring_takes_the_colors_in_order_from_the_key_to_the_edge() {
        let (red, green, blue) = (
            Rgb::new(255, 0, 0),
            Rgb::new(0, 255, 0),
            Rgb::new(0, 0, 255),
        );
        let list = vec![red, green, blue];
        let g = row();
        let mut e = Ripple::new(params(list.clone(), 1.0));
        render(&mut e, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        // The ring's color depends on its age over its 2.2 s life, wherever it is read.
        let at_age = |e: &mut Ripple, age: f32| {
            let (out, _) = render(e, &g, secs(age), &[]);
            let peak = peak(&out);
            assert_eq!(peak, (age * RING_SPEED).round() as usize, "age {age}");
            out[peak].rgb
        };
        assert_eq!(at_age(&mut e, 0.5), gradient::open(&list, 0.5 / 2.2));
        assert_eq!(at_age(&mut e, 1.1), green, "halfway through its life");
        assert_eq!(at_age(&mut e, 2.0), gradient::open(&list, 2.0 / 2.2));
        // Near the end every lit key is nearly the last color.
        let (out, _) = render(&mut e, &g, secs(2.15), &[]);
        assert!(out.iter().all(|px| px.a == 0 || px.rgb.b > 200), "{out:?}");
    }

    #[test]
    fn the_pressed_key_is_the_first_color_while_held() {
        let g = row();
        let (red, blue) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        let mut e = Ripple::new(params(vec![red, blue], 1.0));
        render(&mut e, &g, ms(0), &[down(3, ms(0))]);
        let (out, _) = render(&mut e, &g, secs(5.0), &[]);
        assert_eq!(out[3], Rgba::opaque(red));
    }

    #[test]
    fn the_ring_is_round_on_a_two_dimensional_board() {
        // 9 x 9: from the center key, keys 4 units left/right/up/down are at the same coverage.
        let g = grid(9, 9);
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        render(&mut e, &g, ms(0), &[down(40, ms(0)), up(40, ms(0))]);
        let (out, _) = render(&mut e, &g, secs(4.0 / RING_SPEED), &[]);
        let at = |row: usize, col: usize| out[row * 9 + col];
        assert!(at(4, 8).a > 100);
        assert_eq!(at(4, 8), at(4, 0));
        assert_eq!(at(4, 8), at(0, 4));
        assert_eq!(at(4, 8), at(8, 4));
        // The diagonal is 4 * sqrt(2) = 5.7 units out: dark.
        assert_eq!(at(0, 0), Rgba::CLEAR);
    }

    #[test]
    fn the_ring_is_a_circle_on_a_wide_board_too() {
        // 3 x 15, press the middle of the left edge: the key 4 columns away and the key 1 row away
        // are at distances 4 and 1, not the same fraction of the layout.
        let g = grid(3, 15);
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        render(&mut e, &g, ms(0), &[down(15, ms(0)), up(15, ms(0))]);
        let (out, _) = render(&mut e, &g, secs(4.0 / RING_SPEED), &[]);
        assert!(out[15 + 4].a > out[15 + 3].a); // on the ring
        assert_eq!(out[4].a, out[15 * 2 + 4].a); // symmetric
        assert!(out[1].a == 0); // the key above the origin is 1 unit out, not on the ring
    }

    #[test]
    fn speed_scales_the_ring_and_its_life() {
        let g = row();
        let mut fast = Ripple::new(params(vec![CYAN], 2.0));
        render(&mut fast, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        // Twice as fast: radius 9 after half a second, gone after 1.1 s.
        let (out, _) = render(&mut fast, &g, ms(500), &[]);
        assert_eq!(peak(&out), 9);
        let (out, next) = render(&mut fast, &g, ms(1200), &[]);
        assert!(out.iter().all(|px| *px == Rgba::CLEAR));
        assert_eq!(next, Next::OnInput);
    }

    #[test]
    fn concurrent_rings_overlap_and_expire_on_their_own_clock() {
        let g = row();
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        let events = [
            down(0, ms(0)),
            up(0, ms(0)),
            down(20, ms(500)),
            up(20, ms(500)),
        ];
        render(&mut e, &g, ms(0), &events[..2]);
        let (out, _) = render(&mut e, &g, ms(500), &events[2..]);
        // Ring 0 is 4.5 out; ring 20 starts at its key.
        assert!(out[4].a > 0 && out[5].a > 0);
        assert!(out[20].a > 0);
        // At 1.0 s ring 0 is at 9, ring 20 (age 0.5) at 20 - 4.5 = 15.5.
        let (out, _) = render(&mut e, &g, ms(1000), &[]);
        assert!(out[9].a > 0 && out[15].a > 0 && out[16].a > 0);
        // Ring 0 expires at 2.2 s, ring 20 at 2.7 s: still animating in between, then idle.
        let (_, next) = render(&mut e, &g, ms(2300), &[]);
        assert!(matches!(next, Next::At(_)));
        let (out, next) = render(&mut e, &g, ms(2800), &[]);
        assert!(out.iter().all(|px| *px == Rgba::CLEAR));
        assert_eq!(next, Next::OnInput);
    }

    #[test]
    fn a_held_key_stays_lit_after_its_ring_is_gone() {
        let g = row();
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        render(&mut e, &g, ms(0), &[down(3, ms(0))]);
        let (out, next) = render(&mut e, &g, secs(5.0), &[]);
        assert_eq!(lit(&out), vec![3]);
        assert_eq!(out[3], Rgba::opaque(CYAN));
        assert_eq!(next, Next::OnInput);
        // Released: fades, then the effect sleeps again.
        let (out, next) = render(&mut e, &g, secs(5.5), &[up(3, secs(5.5))]);
        assert_eq!(out[3], Rgba::opaque(CYAN));
        assert!(matches!(next, Next::At(_)));
        let (out, next) = render(&mut e, &g, secs(6.7), &[]);
        assert_eq!(out[3], Rgba::CLEAR);
        assert_eq!(next, Next::OnInput);
    }

    #[test]
    fn a_space_press_starts_one_ring_from_the_middle_of_the_bar() {
        use crate::testing::{bar_grid, board_60, named};

        let press = |key| named(key, KeyState::Down, ms(0));
        let space = press(KeyId::Space);
        for segmented in [true, false] {
            let mut e = Ripple::new(params(vec![CYAN], 1.0));
            let (out, _) = render(&mut e, &bar_grid(segmented), ms(0), &[space]);
            assert_eq!(e.rings.len(), 1);
            assert_eq!(e.rings[0].origin, [2.5, 1.5]);
            // Every LED of the bar is held: lit together, fully.
            assert!(out[1..].iter().all(|px| px.a == 255 && *px == out[1]));
        }
        // A bar of four has no LED in its middle: the ring is even on both sides all the same.
        let layout = board_60();
        let g = KeyGrid::from_layout(&layout);
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        render(&mut e, &g, ms(0), &[space]);
        let bar: Vec<f32> = layout
            .slots(KeyId::Space)
            .map(|i| layout.keys[i].rect)
            .map(|[x, _, w, _]| x + w / 2.0)
            .collect();
        assert_eq!((bar.len(), e.rings.len()), (4, 1));
        let middle = bar.iter().sum::<f32>() / 4.0;
        assert!((e.rings[0].origin[0] - middle).abs() < 1e-3);
        // Another key in the same frame has a ring of its own.
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        render(&mut e, &g, ms(0), &[space, press(KeyId::KeyF)]);
        assert_eq!(e.rings.len(), 2);
    }

    #[test]
    fn three_rings_follow_each_other_with_dark_between_and_all_end() {
        let g = row();
        let mut params = params(vec![CYAN], 1.0);
        params.dials.set(ripple::ALL, "rings", 3.0);
        params.dials.set(ripple::ALL, "width", 2.0);
        let mut e = Ripple::new(params);
        render(&mut e, &g, ms(0), &[down(0, ms(0)), up(0, ms(0))]);
        // 2.6 keys apart: at 13, 10.4 and 7.8 keys, each weaker for its age and its place.
        let (out, _) = render(&mut e, &g, secs(13.0 / RING_SPEED), &[]);
        assert!([13, 10, 8].iter().all(|&i| out[i].a > 30), "{out:?}");
        assert_eq!((out[15].a, out[6].a), (0, 0));
        // The last one ends 2 x 2.6 / 9 s after the first.
        let (_, next) = render(&mut e, &g, ms(2700), &[]);
        assert!(matches!(next, Next::At(_)));
        let (_, next) = render(&mut e, &g, ms(2800), &[]);
        assert_eq!(next, Next::OnInput);
    }

    #[test]
    fn many_presses_keep_at_most_max_rings() {
        let g = row();
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        let events: Vec<_> = (0..200).map(|i| down(i % 21, ms(0))).collect();
        render(&mut e, &g, ms(0), &events);
        assert_eq!(e.rings.len(), MAX_RINGS);
    }

    /// 10,000 frames of a full-size board with 8 rings in flight. Slow in debug builds:
    /// `cargo test --release -p effects -- --ignored bench --nocapture`.
    #[test]
    #[ignore = "benchmark: run in release"]
    fn bench_ripple_110_keys_8_rings() {
        let g = grid(5, 22);
        assert_eq!(g.len(), 110);
        let mut e = Ripple::new(params(vec![CYAN], 1.0));
        let events: Vec<_> = (0..8).map(|i| down(i * 13, ms(0))).collect();
        let mut out = vec![Rgba::CLEAR; g.len()];
        e.render(&g.ctx(ms(0), ms(0), &events), &mut out);
        assert_eq!(e.rings.len(), 8);
        let mut checksum = 0u64;
        let start = std::time::Instant::now();
        for i in 0..10_000u64 {
            // Time cycles inside the rings' lifetime, so all 8 stay in flight.
            let t = ms(i % 200 * 10);
            out.fill(Rgba::CLEAR);
            e.render(&g.ctx(t, ms(10), &[]), &mut out);
            checksum += out.iter().map(|px| u64::from(px.a)).sum::<u64>();
        }
        let elapsed = start.elapsed();
        println!(
            "ripple bench: 10000 frames, 110 keys, 8 rings: {elapsed:?} (checksum {checksum})"
        );
        assert_eq!(e.rings.len(), 8);
        assert!(checksum > 0);
        assert!(elapsed < ms(200), "{elapsed:?}");
    }
}
