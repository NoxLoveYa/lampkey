# UX: superseded design

Text replaced by Lighting v2 (the old `UX.md` and `LIGHTING.md`, both in git history). Kept for reference; the
current rules are in those two files.

## Add-layer gallery (§2.1, before Lighting v2)

- The gallery showed a Back button, the title, the count "3 of 16" and one line about placement.
- Three groups: **Color** (Static color, Per-key paint), **Animated** (Breathing, Wave, Spectrum cycle) and
  **Reacts to typing** (Reactive ripple, Reactive key fade). The privacy note headed the reactive group.
- Tile descriptions:

  | Effect | Description |
  |---|---|
  | Static color | One color on every key |
  | Per-key paint | Paint keys one by one |
  | Breathing | One color fades in and out |
  | Wave | Colors roll across the keys |
  | Spectrum cycle | Every key cycles through hues |
  | Reactive ripple | Rings spread from each press |
  | Reactive key fade | Pressed keys glow, then fade |

- Tile: 8 px padding, 6 px radius, 76 px thumbnail column with a 12 px gap. Name 13 px/600, description 12 px
  `tx-2`. The tile was about 48 px tall; the thumbnail was about 70×27 px.

## Inspector colors (§2.4, before Lighting v2)

- "The effect only decides how they move and blend; there are no preset palettes."
- "The picker below ("Color k of N") is the one color control and edits the selected swatch."
- "A "Rainbow" quick-fill button replaces the list with six hues. It is the only preset."

## Layer rows (§2.5, before Lighting v2)

- Rows were 44 px. Grip 16 px, eye 28 px, thumbnail 22 px, actions 3 × 28 px.
