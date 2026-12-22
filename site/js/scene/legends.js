// What is printed on the caps: lowercase, one size, one light weight, and a few line icons. Both boards draw from here.

const FAMILY = '"Mona Sans", Geist, system-ui, sans-serif';
const WEIGHT = 420;
export const LEGEND_FONT = `${WEIGHT} 28px ${FAMILY}`;

const WORDS = {
  Backspace: 'back', PrintScreen: 'print', ScrollLock: 'scroll', Pause: 'pause', Insert: 'ins', PageUp: 'pg up', PageDown: 'pg dn',
  NumLock: 'num', NumpadEnter: 'enter', CapsLock: 'caps', ContextMenu: 'menu', Space: '',
};
// strokes in a box of -1..1
const ARROW = [[[0, 0.8], [0, -0.8]], [[-0.6, -0.2], [0, -0.8], [0.6, -0.2]]];
const TURN = { ArrowUp: 0, ArrowRight: 1, ArrowDown: 2, ArrowLeft: 3 };
const MODIFIER = /^(Escape|F\d|Tab|Caps|Shift|Control|Meta|Alt|Context|Enter|Backspace|Backslash|Print|Scroll|Pause|Insert|Delete|Home|End|Page|Arrow|NumLock|Numpad(Divide|Multiply|Subtract|Add|Enter))/;

/** The keys around the letters: their caps are a tone darker. */
export const isModifier = (id) => MODIFIER.test(id);

/** The legend of `key` ({ id, label }) around (x, y) in the context's colours; `size`: the font size, `room`: the most it may be wide. */
export function drawLegend(g, key, x, y, size, room) {
  if (key.id in TURN || key.id.startsWith('Meta')) {
    const s = size * 0.42;
    g.save();
    g.translate(x, y);
    if (key.id in TURN) {
      g.rotate((TURN[key.id] * Math.PI) / 2);
      g.lineWidth = size * 0.085;
      g.lineCap = 'round';
      g.lineJoin = 'round';
      g.beginPath();
      for (const line of ARROW) line.forEach(([px, py], i) => (i ? g.lineTo(px * s, py * s) : g.moveTo(px * s, py * s)));
      g.stroke();
    } else {
      for (const px of [-1, 0.12]) for (const py of [-1, 0.12]) g.fillRect(px * s, py * s, 0.88 * s, 0.88 * s);
    }
    g.restore();
    return;
  }
  const text = WORDS[key.id] ?? key.label.toLowerCase();
  g.font = `${WEIGHT} ${size}px ${FAMILY}`;
  g.textAlign = 'center';
  g.textBaseline = 'middle';
  g.fillText(text, x, y, room);
}
