# Scenes

The effects behind `{ "type": "scene" }` (`docs/ARCHITECTURE.md`, "Scenes"). Keyboards are tiny (15 x 5 key
units): big shapes, motion, real black between them.

## Add one (`star_field`, ambient)

1. `core/src/scene.rs`: an entry at the end of the `ambient` or `reactive` block (`StarField { label, ... }`).
2. `ambient/star_field.rs` (or `reactive/`): a type with `new(colors, speed, direction)` and `impl Effect`,
   declared and re-exported in that folder's `mod.rs`.
3. `mod.rs`: one arm in `build`, in the matching block.

Then one or more `presets/lab/<slug>.json` (copy one; a test demands at least one per scene).
`stack-<name>.json` is a `kind: "profile"` of up to 3 layers with a scene among them, the top one first. Names are
unique across `presets/lab`, `effect` and `profile`.

## Rules, checked by `tests.rs` over every scene

- A function of `ctx.t`, `dt`, input and state: no clock, no RNG crate. Randomness is `noise::hash`.
- Right with 1, 2 and 16 colours, speed 0.1 and 4, `dt` 0 and days, an empty and a one-key board.
- At most 3 flashes a second per key, at speed 4 and under fast typing too. A key's answer to its own
  press does not count. White is the test's worst case.
- `covers: true` means every key is opaque. Else leave untouched keys at `Rgba::CLEAR`.
- Reactive: transparent and `Next::OnInput` at rest, within 30 s of scene time. Keep position and time only.
- Reactive: a press lights its key in the same frame, and the space bar answers on all its LEDs.
- Median under 60 µs for 126 keys (bench).

`guard/` wraps every reactive scene: `bar.rs` copies the middle LED of a held space bar to the others, then
`limiter.rs` holds back a key that would flash a fourth time in a second. A scene does neither itself. The compositor
runs the same limit over the final colour of a profile with a scene and more than one layer.

## Helpers

| File | What |
|---|---|
| `space.rs` | `positions(ctx)` and `key_pos` in key units, `time(ctx, speed)`, `heading(direction)` |
| `noise.rs` | `hash(x, y, z)`, `noise` (2D + time), `fbm` |
| `tone.rs` | `gradient::looped` / `open` (palette), `smoothstep`, `dim`, `alpha` |
| `stepper.rs` | `Stepper`: fixed time steps, capped per frame |
| `field.rs` | `Field`: a grid over the board, `bump`, `sample` at a key |
| `presses.rs` | `Presses`: bounded list of presses with position, press and release time |
| `lights.rs` | `Light`, `glow`, `to_segment`, `cycle`, `pick`: moving lights and the brightest one at a key |
| `laps.rs` | `lap`, `turn`, `mix`: loops that stay smooth after days |
| `touches.rs` | `Touches`: the presses a reactive scene still draws, with hold time and crowding |
| `canvas.rs` | `Canvas`: points, streaks and fields of light that add up per key |
| `reactive/glow.rs` | `Glow`, `events`, `seconds`, soft shapes, for the slow reactive scenes |

`crate::builtin::next_frame(ctx.t)` asks for the next frame. A slow scene asks `Next::At` later.

## Look and measure

Contact sheet (PNG path printed; default board 60HE+, default folder `target/fx-sheets`):

```sh
cargo run --release -p effects --example sheet -- <scene|preset.json|folder|all>
    [--board <layout.json>] [--out <dir>] [--from <s>] [--span <s>]
```

Reactive sheets play one press, a held key, a burst and the space bar, one row each.

```sh
cargo test --release -p effects --lib -- --ignored bench_scenes --nocapture
cargo xtask fx-lab                  # writes mockup/fx-lab/index.html, open it from disk
node mockup/fx-lab/check.mjs        # after fx-lab; Playwright, or PLAYWRIGHT=<its package folder>
```
