// The two solids of the board, as rings of rounded rectangles stacked from bottom to top. A ring is stored without its
// size: the vertex shader adds the half size of the key (or the body), so one mesh serves every key width.
// Vertex: corner sign (2), direction on the corner's arc (2), height, inset, corner radius, scale, normal (out, up), part.

export const STRIDE = 11;
/** Height of a key's top face over the plate, in key units. */
export const CAP_TOP = 0.21;
/** How far the body reaches past the keys, and its lowest and highest point. */
export const CASE = { pad: 0.36, y0: -0.36, y1: 0 };

// [height, inset, radius, scale, normal out, normal up, part]
const CAP_RINGS = [
  [0.0, 0.0, 0.15, 1, 1, 0.02, 0],
  [0.125, 0.010, 0.155, 1, 1, 0.08, 0],
  [0.168, 0.024, 0.16, 1, 0.9, 0.45, 0],
  [0.196, 0.052, 0.155, 1, 0.52, 0.86, 0],
  [0.21, 0.1, 0.145, 1, 0.06, 1, 0],
  [0.21, 0.1, 0.145, 1, 0, 1, 1],
  [0.205, 0.1, 0.145, 0.55, 0, 1, 1],
  [0.202, 0.1, 0.145, 0.0, 0, 1, 1],
];

// a slab with a wide soft edge below and a narrow polished chamfer above; its top is one closed face
const CASE_RINGS = [
  [-0.36, 0.2, 0.4, 1, 0.3, -0.95, 0],
  [-0.33, 0.09, 0.5, 1, 0.75, -0.66, 0],
  [-0.26, 0.015, 0.56, 1, 0.98, -0.2, 0],
  [-0.2, 0.0, 0.58, 1, 1, 0, 0],
  [-0.045, 0.0, 0.58, 1, 1, 0, 0],
  [-0.045, 0.0, 0.58, 1, 0.72, 0.7, 2],
  [0.0, 0.045, 0.54, 1, 0.72, 0.7, 2],
  [0.0, 0.045, 0.54, 1, 0, 1, 1],
  [0.0, 0.045, 0.54, 0, 0, 1, 1],
];

function build(rings, segments) {
  const corners = [[1, 1], [-1, 1], [-1, -1], [1, -1]];
  const around = corners.length * (segments + 1);
  const vertices = [];
  for (const [y, inset, radius, scale, out, up, part] of rings) {
    corners.forEach(([sx, sz], c) => {
      for (let i = 0; i <= segments; i++) {
        const a = ((c + i / segments) * Math.PI) / 2;
        vertices.push(sx, sz, Math.cos(a), Math.sin(a), y, inset, radius, scale, out, up, part);
      }
    });
  }
  const indices = [];
  for (let r = 0; r + 1 < rings.length; r++) {
    for (let i = 0; i < around; i++) {
      const j = (i + 1) % around;
      const a = r * around + i;
      const b = r * around + j;
      indices.push(a, a + around, b, b, a + around, b + around);
    }
  }
  return { vertices: new Float32Array(vertices), indices: new Uint16Array(indices) };
}

export const capMesh = (segments) => build(CAP_RINGS, segments);
export const caseMesh = () => build(CASE_RINGS, 10);
