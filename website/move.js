// Everything that moves. Nobody who asked for less movement sees any of it, and nothing is hidden from them.
const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
if (!still && 'IntersectionObserver' in window) document.documentElement.classList.add('moves');
const $ = (what, where = document) => where.querySelector(what), all = (what, where = document) => [...where.querySelectorAll(what)];

// Runs once, when this comes into sight.
function seen(what, run, much = .35, edge = 0) {
  if (!what) return;
  if (still || !('IntersectionObserver' in window)) return run();
  const eye = new IntersectionObserver(all => { if (all.some(e => e.isIntersecting)) { eye.disconnect(); run(); } }, { threshold: much, rootMargin: `0px 0px -${edge}% 0px` });
  eye.observe(what);
}
// Counts from one number to another.
function count(from, to, ms, show, done) {
  if (still) { show(to); return done?.(); }
  const begin = performance.now();
  const step = now => { const t = Math.min(1, (now - begin) / ms); show(from + (to - from) * (1 - (1 - t) ** 3)); t < 1 ? requestAnimationFrame(step) : done?.(); };
  requestAnimationFrame(step);
}
// A covered heading counts as almost out of sight, so any bit of it is enough.
for (const h of all('main h2:not(.plain)')) { h.classList.add('room-for'); seen(h, () => h.classList.add('seen'), 0, 8); }
for (const w of all('.watch')) seen(w, () => w.classList.add('seen'), .4);
// The menu on narrow screens closes after a choice, a press beside it, or Escape.
const menu = $('.menu');
if (menu) {
  document.addEventListener('click', e => { if (menu.open && !e.target.closest('.menu summary')) menu.open = false; });
  document.addEventListener('keydown', e => { if (e.key === 'Escape' && menu.open) { menu.open = false; $('summary', menu).focus(); } });
}
