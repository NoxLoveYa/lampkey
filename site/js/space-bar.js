// The LEDs under the space bar of 60 / 80 % boards are the layout keys `Space.1`..`Space.5` (docs/SPACE-LEDS.md).
// They are one cap on the board and one key for the visitor: this file is what the drawing and the key handling share.

const SLOT = /^Space\.(\d)$/;

export const isSpaceSlot = (id) => SLOT.test(id);

// Per key of `layout`: [joinLeft, joinRight], true when the next slot of the bar sits on that side. The drawing
// leaves no gap on a joined side, as the app's board does (`geometry::joins`).
export function barJoins(layout) {
  const ids = new Set(layout.keys.map((k) => k.id));
  return layout.keys.map((k) => {
    const m = SLOT.exec(k.id);
    if (!m) return [false, false];
    const n = Number(m[1]);
    return [ids.has(`Space.${n - 1}`), ids.has(`Space.${n + 1}`)];
  });
}
