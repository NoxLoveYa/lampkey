# Scenes

The effects behind `{ "type": "scene" }` (`docs/ARCHITECTURE.md`, "Scenes"). Keyboards are tiny (15 x 5 key
units): big shapes, motion, real black between them.

## Add one (`star_field`, ambient)

1. `core/src/scene.rs`: an entry at the end of the `ambient` or `reactive` block (`StarField { label, ... }`).
2. `ambient/star_field.rs` (or `reactive/`): a type with `new(p: Params)` and `impl Effect`,
   declared and re-exported in that folder's `mod.rs`.
3. `mod.rs`: one arm in `build`, in the matching block.
4. `core/src/dial/<block>.rs`: an empty `ALL` for it, and its arm in `EffectKind::dials` (`core/src/dial.rs`).
5. `GOLDEN_RECORD=<folder> cargo test -p effects default_is_today` writes the golden files anew; take over only
   the new scene's lines into `tests/golden/`.

Then one or more presets: `presets/effect/<slug>.json` or `presets/profile/<slug>.json` (copy one), and a row in
`core/src/preset_builtin.rs`. A test demands for every scene a preset that draws no other. A preset is not named
like another scene.
A scene with the role Base may stand alone (`kind: "effect"`). Any other needs a base below it: a
`kind: "profile"` of 2 or 3 layers, the top one first, the base last (`cargo xtask presets check`). Many Base
scenes leave half the keys dark: put a dim Still or slow Wave below unless the dark is the point.
A preset that mixes scenes does not count as the preset of one. Names are unique across `effect` and `profile`.

## Give one a setting (a *dial*)

The design and every planned dial: `docs/EFFECT-SETTINGS.md`. The plain effects do it the same way.

1. `core/src/dial/<block>.rs`, in the module of the effect: one constant each, made with `percent`, `seconds`,
   `keys`, `count` or `choice`, and listed in `ALL` in the order the screen shows them. `tide` is the example.
2. In `new`, add `dials` to the `Params` pattern and read each once: `dials.part(&tide::LOW)` (percent) or
   `dials.get(&tide::REST_LOW)`.
3. Seconds are real: multiply them by `speed`. At the default the picture is bit for bit what it was: the golden
   test compares it. A redraw the owner asked for is the exception, listed in `docs/EFFECT-SETTINGS.md` 1.
4. A dial that changes a cycle must not make a key jump at its default, and a simulation stays stable at both ends.

`tests/dials.rs` then checks it by itself: it can be seen, its ends do not strobe, go dark or break on odd boards
(a reactive one still answers and sleeps; `Plankton`, `Jelly` and `PoolLight` hold the WCAG limit). A range that
fails is narrowed, here and in the spec's tables. Once released, id, meaning, default and range are permanent
(`core/src/dial/released.txt`).

## Rules, checked by `tests/` over every scene

- A function of `ctx.t`, `dt`, input and state: no clock, no RNG crate. Randomness is `noise::hash`.
- Right with 1, 2 and 16 colours, speed 0.1 and 4, `dt` 0 and days, an empty and a one-key board.
- Every default colour can be seen, and every offered direction looks different.
- At most 3 flashes a second per key (the limiter's measure, below), with white, red, blue and the default
  colours, at speeds 1 and 4, under typing and held keys. Every shipped preset too. The board does not jump from dark to bright within 100 ms while one types; eight keys at once may
  light it.
- `covers: true` means every key is opaque. Else leave untouched keys at `Rgba::CLEAR`. In a stack, an opaque
  dark key still shows what is below unless the layer's `blend` is `cover` (`../compositor.rs`). `Layer::new`
  picks `cover` for a scene that is a shadow (`Eclipse`).
- Reactive: transparent and `Next::OnInput` at rest, within 30 s of scene time. Keep position and time only. A
  full list drops released entries before held ones (`touches::make_room`). A release without a press does
  nothing.
- Reactive: a press lights its key in the same frame, the space bar answers on all its LEDs, keys pressed all at
  once all answer, and a held key keeps its light while others are typed.
- Median under 50 µs for the 108 keys of the Two HE (bench).

## What is done for a scene

`guard/` wraps every reactive scene, so none of them does this itself:

- `bar.rs` copies the middle LED of a held space bar to the others.
- `flash.rs` shows every press: a key the scene answers less brightly flashes in the first colour (150 ms of
  scene time), and a key already lit above 0.7 dips to 0.7 of its light for 60 ms.

`../limiter.rs` runs in the compositor, on the final colour of every profile with a scene. A flash is a rise of
the brightest channel by 0.4 of full or more after a fall as large. A fourth rise in a second is held back, the
third is kept for the key's own press, and a key with three spent does not fall that far. A scene whose own
motion twinkles slows or softens it instead of leaning on the limiter: `Plankton`, `Jelly` and `PoolLight` hold
3 a second of relative luminance steps of 0.1 (WCAG), with their own test.

## Helpers

| File | What |
|---|---|
| `space.rs` | `positions(ctx)` and `key_pos` in key units, `events`, `distance`, `mix`, `time`, `heading` |
| `noise.rs` | `hash(x, y, z)`, `noise` (2D + time), `fbm` |
| `tone.rs` | `gradient::looped` / `open` (palette), `smoothstep`, `dim`, `alpha` |
| `stepper.rs` | `Stepper`: fixed time steps, capped per frame |
| `field.rs` | `Field`: a grid over the board, `bump`, `sample` at a key |
| `lights.rs` | `Light`, `glow`, `to_segment`, `cycle`, `pick`: moving lights and the brightest one at a key |
| `laps.rs` | `turn`, `mix`: loops that stay smooth after days |
| `touches.rs` | `Touches`: the presses a reactive scene still draws, with hold time and crowding |
| `canvas.rs` | `Canvas`: points, streaks and fields of light that add up per key |
| `paint.rs` | `over`: paint that hides what is under it; `vivid`, `blend`; `Nearest`: lines one key wide |
| `reactive/glow.rs` | `Glow`, `seconds`, soft shapes, for the slow reactive scenes |

`crate::builtin::next_frame(ctx.t)` asks for the next frame. A slow scene asks `Next::At` later.

## Look and measure

Contact sheet (PNG path printed; default board 60HE+, default folder `target/fx-sheets`):

```sh
cargo run --release -p effects --example sheet -- <effect|preset.json|folder|all|dials>
    [--set <setting>=<value>]... [--board <layout.json>] [--out <dir>] [--from <s>] [--span <s>]
```

`dials` draws every effect with settings as it comes and with each at each end; `--set` one effect with settings
changed, such as `tide --set rest_low=3 --set rest_high=3`. Reactive sheets play one press, a held key, a burst
and the space bar, one row each. A push to an `fx*` branch draws them in the `effects` workflow.

```sh
cargo test --release -p effects --lib -- --ignored bench_scenes --nocapture
cargo xtask fx-lab                  # writes mockup/fx-lab/index.html, open it from disk
node mockup/fx-lab/check.mjs        # after fx-lab; Playwright, or PLAYWRIGHT=<its package folder>
```
