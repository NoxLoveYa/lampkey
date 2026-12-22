# Scenes

The effects behind `{ "type": "scene" }` (`docs/ARCHITECTURE.md`, "Scenes"). Keyboards are tiny (15 x 5 key
units): big shapes, motion, real black between them.

## Add one (`star_field`, ambient)

1. `core/src/scene.rs`: an entry at the end of the `ambient` or `reactive` block (`StarField { label, ... }`).
2. `ambient/star_field.rs` (or `reactive/`): a type with `new(colors, speed, direction)` and `impl Effect`,
   declared and re-exported in that folder's `mod.rs`.
3. `mod.rs`: one arm in `build`, in the matching block.

Then one or more `presets/lab/<slug>.json` (copy one; a test demands at least one per scene).

## Rules, checked by `tests.rs` over every scene

- A function of `ctx.t`, `dt`, input and state: no clock, no RNG crate. Randomness is `noise::hash`.
- Right with 1, 2 and 16 colours, speed 0.1 and 4, `dt` 0 and days, an empty and a one-key board.
- At most 3 flashes a second per key, at speed 4 too. White is the test's worst case.
- `covers: true` means every key is opaque. Else leave untouched keys at `Rgba::CLEAR`.
- Reactive: transparent and `Next::OnInput` at rest, within 30 s of scene time. Keep position and time only.
- Median under 60 µs for 126 keys (bench).

## Helpers

| File | What |
|---|---|
| `space.rs` | `positions(ctx)` and `key_pos` in key units, `time(ctx, speed)`, `heading(direction)` |
| `noise.rs` | `hash(x, y, z)`, `noise` (2D + time), `fbm` |
| `tone.rs` | `gradient::looped` / `open` (palette), `smoothstep`, `dim`, `alpha` |
| `stepper.rs` | `Stepper`: fixed time steps, capped per frame |
| `field.rs` | `Field`: a grid over the board, `bump`, `sample` at a key |
| `presses.rs` | `Presses`: bounded list of presses with position, press and release time |

`crate::builtin::next_frame(ctx.t)` asks for the next frame. A slow scene asks `Next::At` later. Drop the
`allow(dead_code)` in `mod.rs` once every helper has a caller.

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
