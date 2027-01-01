// The character on the pages: <canvas class="figure" data-mood="wave">. It is worked out dot by dot in mascot.js, without a
// library. It only moves while it is on the screen, twelve pictures a second, and stands still for whoever asked for that.
import { draw, INK } from '/mascot.js';
const still = matchMedia('(prefers-reduced-motion: reduce)').matches, night = matchMedia('(prefers-color-scheme: dark)'), pi = Math.PI;
const soft = t => { t = Math.min(1, Math.max(0, t)); return t * t * (3 - 2 * t); }, hop = (t, a, b) => t < a || t > b ? 0 : Math.sin((t - a) / (b - a) * pi);
const pointer = { x: 0, y: 0, at: -1e9 };
addEventListener('pointermove', e => { pointer.x = e.clientX; pointer.y = e.clientY; pointer.at = performance.now(); }, { passive: true });

// What each one does. `t` are the seconds since it came into sight.
const MOODS = {
  // Lands, waves, and is glad.
  wave: t => { const fall = 1 - soft(t / .45), squash = hop(t, .42, .75), up = soft((t - .8) / .3) * (1 - soft((t - 3.1) / .4));
    return { up: fall * 1.5, h: 1.22 - .3 * squash, gap: .4 + .3 * fall + .22 * hop(t, .6, 1.05) - .1 * squash, smile: t > .8 && t < 3.3 ? 1 : 0, yaw: -.16, tilt: .05 * Math.sin(t * 7) * up,
      right: [1.34 + .1 * up + .16 * Math.sin(t * 9) * up, .62 + 1.02 * up, .35 + .1 * up] }; },
  // Holds a magnifying glass and looks through the page.
  search: t => { const s = Math.sin(t * .8); return { glass: 1, yaw: -.34 + .12 * s, lookX: -.5 + .3 * s, lookY: -.25, tilt: .03 * s, right: [1.12 + .1 * s, .62 + .06 * Math.sin(t * 1.6), 1.02] }; },
  // Knows that a warning is not nice, and says so.
  sorry: t => ({ worry: .75 * soft(t / .5), h: 1.16, gap: .3, yaw: .2 + .05 * Math.sin(t * .7), lookX: .2, lookY: -.2 + .1 * Math.sin(t * .9), left: [-.7, .5, .95], right: [.7, .5, .95] }),
  // Looks to both sides, and there is nothing.
  lost: t => { const a = (t % 7) / 7, side = a < .4 ? soft(a / .1) : a < .85 ? 1 - 2 * soft((a - .4) / .12) : -1 + soft((a - .85) / .12); return { yaw: .55 * side, lookX: .7 * side, lookY: .25, gap: .46 + .05 * Math.sin(t * 2), tilt: -.07 * side }; },
};
for (const place of document.querySelectorAll('canvas.figure')) {
  const n = +place.dataset.dots || 112, mood = MOODS[place.dataset.mood] || MOODS.wave, pen = place.getContext('2d'), dots = pen.createImageData(place.width = n, place.height = n);
  let begin = 0, last = 0, shown = '', near = false, lx = 0, ly = 0, bits = [], glad = 0, leap = -9;
  const tones = () => INK[place.dataset.ink || (night.matches ? 'night' : 'paper')].map(c => [1, 3, 5].map(i => parseInt(c.slice(i, i + 2), 16)));
  // Dots fly out of its hands and fall down again.
  const throwing = many => { for (let i = 0; i < many; i++) { const side = Math.random() < .5 ? -1 : 1, up = Math.random(); bits.push({ x: n * (.5 + side * .3), y: n * .42, vx: side * n * (.05 + .3 * Math.random()), vy: -n * (.35 + .5 * up), c: 1 + Math.floor(Math.random() * 3), big: Math.random() < .35 }); } };
  const paint = (pose, dt = 0) => { const key = JSON.stringify(pose, (k, v) => typeof v === 'number' ? Math.round(v * 60) / 60 : v); if (key === shown && !bits.length) return; shown = key;
    draw(dots.data, n, pose, INK[place.dataset.ink || (night.matches ? 'night' : 'paper')]); 
    if (bits.length) { const c = tones(), put = (x, y, k) => { if (x < 0 || y < 0 || x >= n || y >= n) return; const at = 4 * (y * n + x); dots.data[at] = c[k][0]; dots.data[at + 1] = c[k][1]; dots.data[at + 2] = c[k][2]; dots.data[at + 3] = 255; };
      for (const b of bits) { b.vy += n * 1.5 * dt; b.x += b.vx * dt; b.y += b.vy * dt; const x = Math.round(b.x), y = Math.round(b.y); put(x, y, b.c); if (b.big) { put(x + 1, y, b.c); put(x, y + 1, b.c); put(x + 1, y + 1, b.c); } }
      bits = bits.filter(b => b.y < n); }
    pen.putImageData(dots, 0, 0); };
  if (still) { paint(mood(2.4)); continue; }
  place.addEventListener('pointerdown', () => { const now = performance.now() / 1000; if (now - leap > .8) { leap = now; throwing(34); } });
  const next = now => {
    if (!near) return; requestAnimationFrame(next);
    if (now - last < (bits.length || now / 1000 - leap < 1 ? 40 : 80)) return; const dt = Math.min(.1, (now - last) / 1000); last = now;
    const t = (now - begin) / 1000, pose = mood(t), box = place.getBoundingClientRect();
    // Its eyes follow the pointer, if there is one.
    const sees = now - pointer.at < 2500 && !pose.smile, wx = sees ? Math.max(-1, Math.min(1, (pointer.x - box.left - box.width / 2) / 420)) : 0, wy = sees ? Math.max(-1, Math.min(1, (box.top + box.height / 2 - pointer.y) / 320)) : 0;
    lx += (wx - lx) * .3; ly += (wy - ly) * .3;
    pose.lookX = (pose.lookX || 0) * (1 - Math.abs(lx)) + lx; pose.lookY = (pose.lookY || 0) * (1 - Math.abs(ly)) + ly * .8; pose.yaw = (pose.yaw || 0) - lx * .22;
    // A blink now and then, and breath.
    const b = t % 3.7; if (b > 3.5 && t > 3) pose.open = .15; pose.gap = (pose.gap ?? .4) + .025 * Math.sin(t * 2.2);
    // Pressed: it jumps for joy.
    const j = now / 1000 - leap; if (j < .75) { pose.up = (pose.up || 0) + 1.1 * Math.max(0, Math.sin(j / .6 * pi)) * (j < .6); pose.h = (pose.h ?? 1.22) - .3 * hop(j, .58, .75); pose.smile = 1; pose.left = [-1.36, 1.5, .35]; pose.right = [1.36, 1.5, .35]; }
    if (pose.smile && !glad) throwing(26); glad = pose.smile;
    paint(pose, dt);
  };
  new IntersectionObserver(all => { const now = all.at(-1).isIntersecting; if (now && !near) { near = true; begin ||= performance.now(); requestAnimationFrame(next); } near = now; }, { threshold: .2 }).observe(place);
}
