// The camera of the 3D boards: it looks at the middle of the board from `yaw` / `pitch`, stands as far away as makes
// the board `fit` of the canvas wide, and puts the board's picture at `anchor`. No matrix library: a view is a rotation
// and a distance. World units are key units: x to the right, y up, z toward the viewer.

const rad = (deg) => (deg * Math.PI) / 180;

/** Column-major 4x4 product a * b. */
function mul(a, b) {
  const o = new Float32Array(16);
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) for (let k = 0; k < 4; k++) o[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k];
  return o;
}

/** World point through a column-major matrix, divided by w: [x, y] in clip space (-1..1). */
function toNdc(m, x, y, z) {
  const w = m[3] * x + m[7] * y + m[11] * z + m[15];
  return [(m[0] * x + m[4] * y + m[8] * z + m[12]) / w, (m[1] * x + m[5] * y + m[9] * z + m[13]) / w];
}

/**
 * view: { yaw, pitch (degrees), fov (degrees, vertical), fit (part of the canvas width the board takes; more than 1
 * lets it run off the sides), maxH (part of the height it may take), anchor: [x, y] in clip space }
 * box: { w, d, y0, y1 } the board's width, depth, and lowest and highest point.
 */
export function createCamera(view, box, aspect) {
  const cy = Math.cos(rad(view.yaw));
  const sy = Math.sin(rad(view.yaw));
  const cp = Math.cos(rad(view.pitch));
  const sp = Math.sin(rad(view.pitch));
  // rotation: yaw about y, then pitch about x
  const R = [cy, sp * sy, -cp * sy, 0, cp, sp, sy, -sp * cy, cp * cy]; // column-major 3x3
  const f = 1 / Math.tan(rad(view.fov) / 2);
  const corners = [];
  for (const x of [-box.w / 2, box.w / 2]) for (const y of [box.y0, box.y1]) for (const z of [-box.d / 2, box.d / 2]) corners.push([x, y, z]);

  const at = (dist) => {
    const near = Math.max(0.5, dist - 40);
    const far = dist + 60;
    const V = new Float32Array([R[0], R[1], R[2], 0, R[3], R[4], R[5], 0, R[6], R[7], R[8], 0, 0, 0, -dist, 1]);
    const P = new Float32Array([f / aspect, 0, 0, 0, 0, f, 0, 0, 0, 0, (far + near) / (near - far), -1, 0, 0, (2 * far * near) / (near - far), 0]);
    const m = mul(P, V);
    const pts = corners.map((c) => toNdc(m, ...c));
    const xs = pts.map((p) => p[0]);
    const ys = pts.map((p) => p[1]);
    return { m, x0: Math.min(...xs), x1: Math.max(...xs), y0: Math.min(...ys), y1: Math.max(...ys) };
  };
  let lo = box.d;
  let hi = 400;
  for (let i = 0; i < 26; i++) {
    const mid = (lo + hi) / 2;
    const b = at(mid);
    if ((b.x1 - b.x0) / 2 > view.fit || (b.y1 - b.y0) / 2 > (view.maxH ?? 1e9)) lo = mid;
    else hi = mid;
  }
  const b = at(hi);
  // shift the picture, not the camera: the perspective stays that of a board seen straight on
  const dx = view.anchor[0] - (b.x0 + b.x1) / 2;
  const dy = view.anchor[1] - (b.y0 + b.y1) / 2;
  const shift = new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, dx, dy, 0, 1]);
  const vp = mul(shift, b.m);
  const eye = [R[2] * hi, R[5] * hi, R[8] * hi];

  return {
    vp,
    eye,
    /** The same camera for a board that stands at (x, y, z) instead of the middle. */
    from: (x, y, z) => ({ vp: mul(vp, new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1])), eye: [eye[0] - x, eye[1] - y, eye[2] - z] }),
    /** A world point in clip space. */
    project: (x, y, z) => toNdc(vp, x, y, z),
    /** The point of the plane at height `y` under a clip-space position: [x, z], or null. */
    pick(nx, ny, y) {
      const vx = ((nx - dx) * aspect) / f;
      const vy = (ny - dy) / f;
      const dir = [R[0] * vx + R[1] * vy - R[2], R[3] * vx + R[4] * vy - R[5], R[6] * vx + R[7] * vy - R[8]];
      if (dir[1] > -1e-4) return null;
      const t = (y - eye[1]) / dir[1];
      return [eye[0] + dir[0] * t, eye[2] + dir[2] * t];
    },
  };
}
