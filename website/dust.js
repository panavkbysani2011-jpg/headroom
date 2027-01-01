// Between two sections the upper one crumbles into the lower one, in the same dots the character is made of. The dots fall while
// you scroll, faster if you are faster, and make way for the pointer. They stay in the empty strip above the words.
// Only what is on the screen is drawn. Whoever asked for less movement sees the dots, but standing still.
const still = matchMedia('(prefers-reduced-motion: reduce)').matches, night = matchMedia('(prefers-color-scheme: dark)');
let grid = [[0]];
while (grid.length < 8) grid = [...grid.map(r => [...r.map(v => 4 * v), ...r.map(v => 4 * v + 2)]), ...grid.map(r => [...r.map(v => 4 * v + 3), ...r.map(v => 4 * v + 1)])];
grid = grid.map(r => r.map(v => (v + .5) / 64));
const paper = () => getComputedStyle(document.body).backgroundColor, pen = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
const back = e => { const c = getComputedStyle(e).backgroundColor; return /, 0\)|transparent/.test(c) ? paper() : c; };
const rgb = c => { pen.fillStyle = c; pen.fillRect(0, 0, 1, 1); return pen.getImageData(0, 0, 1, 1).data; };
const pointer = { x: -1e4, y: -1e4 };
addEventListener('pointermove', e => { pointer.x = e.clientX; pointer.y = e.clientY; }, { passive: true });
addEventListener('pointerleave', () => { pointer.x = pointer.y = -1e4; });
let speed = 0, was = scrollY;

const strips = [];
const parts = [...document.querySelectorAll('.top,.band,footer')];
for (let i = 1; i < parts.length; i++) {
  const place = document.createElement('canvas'); place.className = 'dust'; place.setAttribute('aria-hidden', 'true');
  parts[i].prepend(place);
  const s = { place, upper: parts[i - 1], lower: parts[i], g: place.getContext('2d'), near: false, bits: [], w: 0 };
  strips.push(s);
}
function measure() {
  for (const s of strips) {
    const cell = innerWidth < 700 ? 4 : 6, high = Math.min(150, parseFloat(getComputedStyle(s.lower).paddingTop) - 12);
    s.cell = cell; s.w = s.place.width = Math.ceil(s.lower.clientWidth / cell); s.h = s.place.height = Math.max(4, Math.floor(high / cell));
    s.place.style.width = s.w * cell + 'px'; s.place.style.height = s.h * cell + 'px';
    const a = back(s.upper), b = back(s.lower);
    // Two sections of the same colour have no edge. There only a few blue dots fall.
    s.same = a === b; s.color = rgb(s.same ? getComputedStyle(document.documentElement).getPropertyValue('--sky') : a);
    s.dots = s.g.createImageData(s.w, s.h); s.bits = [];
  }
  for (const s of strips) paint(s, 0, 0);
}
function paint(s, t, dt) {
  const { w, h, bits, color, cell } = s, d = s.dots.data, box = s.place.getBoundingClientRect(); d.fill(0);
  const dot = (x, y) => { if (x < 0 || y < 0 || x >= w || y >= h) return; const k = 4 * (y * w + x); d[k] = color[0]; d[k + 1] = color[1]; d[k + 2] = color[2]; d[k + 3] = 255; };
  // How far this edge has come up on the screen: the further, the more of it has crumbled.
  const come = still ? 1 : Math.min(1, Math.max(0, (innerHeight - box.top) / (innerHeight * .55))), px = (pointer.x - box.left) / cell, py = (pointer.y - box.top) / cell;
  if (!s.same) for (let x = 0; x < w; x++) {
    let edge = come * h * (.5 + .16 * Math.sin(x * .061 + t * .55) + .11 * Math.sin(x * .143 - t * .8) + .07 * Math.sin(x * .37 + t * .3));
    const near = 1 - Math.hypot(x - px, (edge - py) * .8) / 16; if (near > 0) edge *= 1 - near * .75;
    for (let y = 0; y < edge; y++) if (1.12 - y / edge > grid[y & 7][x & 7]) dot(x, y);
  }
  if (still) { if (s.same) for (let x = 3; x < w; x += 11) dot(x, (x * 7) % h); return s.g.putImageData(s.dots, 0, 0); }
  const want = w * (s.same ? .14 : .3) * come + Math.min(w * .5, speed * w * .012);
  for (let n = 0; bits.length < want && n < 1 + w / 24; n++) bits.push({ x: Math.random() * w, y: s.same ? 0 : Math.random() * h * .35 * come, v: 2 + Math.random() * 4, sway: Math.random() * 6.3, big: Math.random() < .22, end: h * (.45 + .55 * Math.random()) });
  for (const b of bits) {
    b.v += dt * (9 + speed * .5); b.y += b.v * dt; b.x += Math.sin(t * 1.7 + b.sway) * dt * 3;
    const dx = b.x - px, dy = b.y - py, r = Math.hypot(dx, dy); if (r < 14 && r > .1) { b.x += dx / r * (14 - r) * dt * 9; b.y += dy / r * (14 - r) * dt * 5; }
    const x = Math.round(b.x), y = Math.round(b.y); dot(x, y); if (b.big && b.y < b.end * .7) { dot(x + 1, y); dot(x, y + 1); dot(x + 1, y + 1); }
  }
  s.bits = bits.filter(b => b.y < b.end);
  s.g.putImageData(s.dots, 0, 0);
}
let last = 0, running = false;
const next = now => {
  if (!strips.some(s => s.near)) { running = false; return; }
  requestAnimationFrame(next);
  if (now - last < 40) return;
  const dt = Math.min(.1, (now - last) / 1000); last = now;
  speed += (Math.min(40, Math.abs(scrollY - was) / (dt * 60)) - speed) * .3; was = scrollY;
  for (const s of strips) if (s.near) paint(s, now / 1000, dt);
};
measure();
new ResizeObserver(() => { if (strips[0] && Math.ceil(strips[0].lower.clientWidth / strips[0].cell) !== strips[0].w) measure(); }).observe(document.body);
night.addEventListener('change', measure);
if (!still) {
  const eye = new IntersectionObserver(all => { for (const e of all) strips.find(s => s.place === e.target).near = e.isIntersecting; if (!running && strips.some(s => s.near)) { running = true; last = performance.now(); was = scrollY; requestAnimationFrame(next); } }, { rootMargin: '40px' });
  for (const s of strips) eye.observe(s.place);
}
