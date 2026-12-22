// The LEDs under the space bar of 60 / 80 % boards are the layout keys `Space.n` (docs/SPACE-LEDS.md): four or five of
// them, numbered left to right, and a number may be missing (no `Space.3` on a bar of four).
// They are one cap on the board and one key for the visitor: this file is what the drawing and the key handling share.

const SLOT = /^Space\.(\d)$/;

export const isSpaceSlot = (id) => SLOT.test(id);

// Per key of `layout`: [joinLeft, joinRight], true when the bar goes on to that side. The drawing leaves no gap on a
// joined side, so the bar is one cap, as in the app.
export function barJoins(layout) {
  const numbers = layout.keys.map((k) => Number(SLOT.exec(k.id)?.[1] ?? NaN));
  return numbers.map((n) => [numbers.some((m) => m < n), numbers.some((m) => m > n)]);
}
