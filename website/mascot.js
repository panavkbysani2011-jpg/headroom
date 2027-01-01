// The mascot of Headroom: the logo, alive. A block, and a lid that floats above it. The gap between them is the headroom.
// A small 3D picture made of nothing but dots: every dot is one ray, and an 8 x 8 pattern decides which of two colours it gets.
// No library. The film and the website use this same file.

/** Everything the figure can do. `h` is how tall the block is: pressed down it gets wider, so it never loses weight. */
export const CALM = { yaw: 0, pitch: 0.2, roll: 0, h: 1.22, gap: 0.4, tilt: 0, lidYaw: 0, lookX: 0, lookY: 0, open: 1, smile: 0, worry: 0, left: [-1.34, 0.62, 0.35], right: [1.34, 0.62, 0.35], hands: 1, zoom: 1, up: 0, lid: 1, wide: 0, deep: 0.74, glass: 0 };
/** From dark to light. */
export const INK = {
  blue: ["#071a3d", "#0f4aa8", "#8fb8f8", "#ffffff"],
  ember: ["#3a1004", "#8f300a", "#ffb27a", "#fff3e8"],
  paper: ["#0a1f47", "#1460d2", "#8fb8f8", "#eaf2ff"],
  night: ["#0b1f45", "#1460d2", "#86b2ff", "#f3f7ff"],
};
const BAYER = (() => {
  let m = [[0]];
  while (m.length < 8) { const n = m.length, q = Array.from({ length: 2 * n }, () => new Array(2 * n)); for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) { const v = 4 * m[y][x]; q[y][x] = v; q[y][x + n] = v + 2; q[y + n][x] = v + 3; q[y + n][x + n] = v + 1; } m = q; }
  return m.map((r) => r.map((v) => (v + 0.5) / 64));
})();
const rgb = (s) => [1, 3, 5].map((i) => parseInt(s.slice(i, i + 2), 16));
const cl = (x, a = 0, b = 1) => (x < a ? a : x > b ? b : x);
const step = (a, b, x) => { const t = cl((x - a) / (b - a)); return t * t * (3 - 2 * t); };

function box(x, y, z, a, b, c, r) {
  const qx = Math.abs(x) - a + r, qy = Math.abs(y) - b + r, qz = Math.abs(z) - c + r;
  const ox = qx > 0 ? qx : 0, oy = qy > 0 ? qy : 0, oz = qz > 0 ? qz : 0;
  return Math.sqrt(ox * ox + oy * oy + oz * oz) + Math.min(Math.max(qx, qy, qz), 0) - r;
}

/** A plate: round corners seen from above, a small edge seen from the side. */
function plate(x, y, z, a, b, c, r, e) {
  const qx = Math.abs(x) - a + r, qz = Math.abs(z) - c + r, ox = qx > 0 ? qx : 0, oz = qz > 0 ? qz : 0;
  const d = Math.sqrt(ox * ox + oz * oz) + Math.min(Math.max(qx, qz), 0) - r + e, h = Math.abs(y) - b + e, od = d > 0 ? d : 0, oh = h > 0 ? h : 0;
  return Math.sqrt(od * od + oh * oh) + Math.min(Math.max(d, h), 0) - e;
}
const FAR = 9.2, SEE = 0.232, MIDDLE = 1.16;
/** How far below the upper edge of the picture (0 to 1) a point of the given height is. */
export const level = (y, pose = {}) => {
  const p = { ...CALM, ...pose }, u = y - MIDDLE;
  return 0.5 - (Math.cos(p.pitch) * u) / (FAR - Math.sin(p.pitch) * u) / (SEE / p.zoom) / 2;
};
/** The height of the top of its lid. */
export const lidTop = (pose = {}) => { const p = { ...CALM, ...pose }; return p.up + 0.1 + p.h + p.gap + 0.29; };

/** Draws the figure into `data` (n x n dots, RGBA). What is not the figure stays clear. */
export function draw(data, n, pose, ink = INK.blue) {
  const p = { ...CALM, ...pose }, tone = ink.map(rgb);
  const wide = p.wide ? 1 : Math.sqrt(CALM.h / p.h), hw = p.wide || 1 + (wide - 1) * 0.55, hh = p.h / 2, hd = p.deep * (1 + (wide - 1) * 0.4), round = Math.min(0.36, hh * 0.92, hw * 0.6);
  const feet = 0.25 * Math.min(1, hw / 0.9), foot = 0.1, mid = foot + hh, top = foot + p.h, lidH = 0.145, lidY = top + p.gap + lidH;
  const cy = Math.cos(p.yaw), sy = Math.sin(p.yaw), cr = Math.cos(p.roll), sr = Math.sin(p.roll), ct = Math.cos(p.tilt), st = Math.sin(p.tilt), cl2 = Math.cos(p.lidYaw), sl = Math.sin(p.lidYaw);
  let part = 0, bx = 0, by = 0, bz = 0;
  const field = (x, y, z, know) => {
    // Turned about its middle, leaning about its feet.
    let X = cy * x - sy * z, Z = sy * x + cy * z, Y = y - p.up;
    const lx = cr * X + sr * Y; Y = -sr * X + cr * Y; X = lx;
    let d = box(X, Y - mid, Z, hw, hh, hd, round), who = 1;
    let u = X, v = Y - lidY, tx = ct * u + st * v; v = -st * u + ct * v; u = tx;
    tx = cl2 * u - sl * Z; const w = sl * u + cl2 * Z;
    if (p.lid) { const e = plate(tx, v, w, 1.04 + (hw - 1) * 0.7, lidH, 0.8, 0.3, 0.1); if (e < d) { d = e; who = 2; } }
    const fx = Math.abs(X) - 0.5 * hw, fy = Y - 0.07, fz = Z - 0.26 * hd / 0.74;
    const g = (Math.sqrt(fx * fx + fy * fy * 3.2 + fz * fz * 0.5) - feet) * 0.55; if (g < d) { d = g; who = 3; }
    if (p.hands > 0.01) for (const h of [p.left, p.right]) {
      const a = X - h[0], b = Y - h[1], c = Z - h[2], k = Math.sqrt(a * a + b * b + c * c) - 0.225 * p.hands; if (k < d) { d = k; who = 4; }
    }
    if (p.glass) { // a magnifying glass in the right hand
      const a = X - p.right[0], b = Y - p.right[1] - 0.56, c = Z - p.right[2] - 0.1;
      const q = Math.sqrt(a * a + b * b) - 0.33, k = Math.min(Math.sqrt(q * q + c * c) - 0.06, box(a, b + 0.55, c, 0.05, 0.2, 0.05, 0.04)); if (k < d) { d = k; who = 5; }
    }
    if (know) { part = who; bx = X; by = Y - mid; bz = Z; }
    return d;
  };
  const cp = Math.cos(p.pitch), sp = Math.sin(p.pitch), far = FAR, see = SEE / p.zoom, eyeY = MIDDLE;
  // The light comes from the upper left, in front.
  const L = [-0.46, 0.74, 0.5], ll = Math.hypot(...L); L[0] /= ll; L[1] /= ll; L[2] /= ll;
  for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) {
    const at = 4 * (j * n + i), sx = ((i + 0.5) / n * 2 - 1) * see, sv = (1 - (j + 0.5) / n * 2) * see;
    data[at + 3] = 0;
    const len = Math.sqrt(sx * sx + sv * sv + 1), dx = sx / len, dy0 = sv / len, dz0 = -1 / len;
    const dy = cp * dy0 + sp * dz0, dz = -sp * dy0 + cp * dz0, ox = 0, oy = eyeY + sp * far, oz = cp * far;
    let t = far - 3.1, hit = false;
    for (let s = 0; s < 56 && t < far + 3.2; s++) { const d = field(ox + dx * t, oy + dy * t, oz + dz * t, false); if (d < 0.003) { hit = true; break; } t += d * 0.92; }
    if (!hit) continue;
    const x = ox + dx * t, y = oy + dy * t, z = oz + dz * t, e = 0.004;
    field(x, y, z, true); const who = part, X = bx, Y = by, Z = bz;
    let nx = field(x + e, y, z) - field(x - e, y, z), ny = field(x, y + e, z) - field(x, y - e, z), nz = field(x, y, z + e) - field(x, y, z - e);
    const nl = Math.hypot(nx, ny, nz) || 1; nx /= nl; ny /= nl; nz /= nl;
    let sh = 1; for (let s = 0, q = 0.05; s < 18 && q < 3; s++) { const d = field(x + nx * 0.02 + L[0] * q, y + ny * 0.02 + L[1] * q, z + nz * 0.02 + L[2] * q); sh = Math.min(sh, 7 * d / q); if (sh < 0.02) { sh = 0; break; } q += cl(d, 0.04, 0.3); }
    const near = cl(0.35 + 0.65 * cl(field(x + nx * 0.22, y + ny * 0.22, z + nz * 0.22) / 0.22));
    const ground = cl((y - p.up) / 0.5, 0.35, 1);
    const sun = Math.max(0, nx * L[0] + ny * L[1] + nz * L[2]) * sh, sky = 0.5 + 0.5 * ny, edge = Math.pow(1 - Math.max(0, -(nx * dx + ny * dy + nz * dz)), 3);
    let light = (0.16 + 0.27 * sky + 0.2 * Math.max(0, nz)) * near * ground + 0.62 * sun + 0.3 * edge * (nx > 0 ? 1 : 0.35);
    if (who === 2) light += 0.05; if (who === 3) light *= 0.72; if (who === 5) light *= 0.5;
    light = cl(light, 0.02, 1);
    let dark = 0, shine = 0;
    // The face lies on the front of the block. It is drawn sharp, without the pattern, so it can always be read.
    if (who === 1 && Z > hd * 0.4) for (const side of [-1, 1]) {
      const size = 0.2 * Math.min(1, hh / 0.36, hw / 0.7), ex = X - side * 0.4 * Math.min(1.1, hw) - p.lookX * 0.2, ey = Y - 0.06 * hh - p.lookY * 0.15 - (p.smile ? 0.02 : 0);
      const tall = size * 1.22, open = Math.max(0.12, p.open);
      if (p.smile > 0.5) { // two arcs, a laugh
        const r = Math.hypot(ex, (ey + 0.07) * 1.05); if (Math.abs(r - size * 0.95) < 0.05 && ey > -0.08) dark = 1;
      } else if (p.open < 0.12) { // asleep: two arcs the other way round
        const r = Math.hypot(ex, (ey - 0.1) * 1.05); if (Math.abs(r - size * 0.9) < 0.042 && ey < 0.05) dark = 1;
      } else {
        const lid = tall * (1 - p.worry * 0.42) - side * ex * 0.55 * p.worry; // worry cuts the eye off, falling to the outside
        if ((ex * ex) / (size * size) + (ey * ey) / (tall * tall * open * open) < 1 && ey < lid) {
          dark = 1; const gx = ex + size * 0.3 - p.lookX * 0.05, gy = ey - tall * (0.36 - 0.42 * p.worry) * open; if (open > 0.4 && Math.hypot(gx, gy) < size * 0.34) shine = 1; if (open > 0.7 && Math.hypot(ex - size * 0.34, ey + tall * 0.36) < size * 0.16) shine = 1;
        }
      }
    }
    let c;
    if (shine) c = tone[3]; else if (dark) c = tone[0];
    else { const v = Math.pow(light, 0.92) * 3.05, k = Math.min(2, Math.floor(v)); c = tone[v - k > BAYER[j & 7][i & 7] ? k + 1 : k]; }
    data[at] = c[0]; data[at + 1] = c[1]; data[at + 2] = c[2]; data[at + 3] = 255;
  }
}
