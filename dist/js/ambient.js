// The light behind the Glass looks. It drifts slowly and takes its colours, and the
// app's accent, from the artwork of what's playing.

import { onPlayerChange, player } from './player.js';
import { smallArt } from './api.js';
import { animating } from './motion.js';

const SIZE = 24;
const BUCKETS = 12;
const GREY = 0.18;
const MOVE_EVERY_MS = 80;
// Where each light starts, how far it wanders (in vmax) and how long there and back takes.
const LIGHTS = [
  { x: -34, y: -44, dx: 26, dy: 18, seconds: 92 },
  { x: 46, y: -18, dx: -22, dy: 24, seconds: 116 },
  { x: 8, y: 20, dx: -20, dy: -20, seconds: 104 },
];
const root = document.documentElement;

function hsl(r, g, b) {
  const [x, y, z] = [r / 255, g / 255, b / 255];
  const max = Math.max(x, y, z);
  const min = Math.min(x, y, z);
  const d = max - min;
  const l = (max + min) / 2;
  if (!d) return [0, 0, l];
  const h = max === x ? ((y - z) / d + 6) % 6 : max === y ? (z - x) / d + 2 : (x - y) / d + 4;
  return [h * 60, d / (1 - Math.abs(2 * l - 1)), l];
}

/** The three hues a picture is mostly made of, or null if it's all greys. */
export function huesOf(pixels) {
  const weight = new Float32Array(BUCKETS);
  const sum = new Float32Array(BUCKETS);
  for (let i = 0; i < pixels.length; i += 4) {
    const [h, s, l] = hsl(pixels[i], pixels[i + 1], pixels[i + 2]);
    const w = s * (1 - Math.abs(2 * l - 1)); // vivid and neither black nor white
    if (w < GREY) continue;
    const bucket = Math.floor(h / (360 / BUCKETS)) % BUCKETS;
    weight[bucket] += w;
    sum[bucket] += w * h;
  }
  const found = [...weight.keys()].filter((i) => weight[i]).sort((a, b) => weight[b] - weight[a])
    .map((i) => Math.round(sum[i] / weight[i]));
  if (!found.length) return null;
  const [main] = found;
  // Neighbouring hues look like one, so a picture of one colour gets two near it.
  const apart = found.filter((h) => Math.min(Math.abs(h - main), 360 - Math.abs(h - main)) > 40);
  return [main, apart[0] ?? (main + 40) % 360, apart[1] ?? (main + 320) % 360];
}

function paint(hues) {
  for (const i of [0, 1, 2]) {
    if (hues) root.style.setProperty(`--h${i + 1}`, String(hues[i]));
    else root.style.removeProperty(`--h${i + 1}`);
  }
}

let shown = '';

function follow() {
  const src = smallArt(player.current?.artwork || '');
  if (src === shown) return;
  shown = src;
  if (!src) { paint(null); return; }
  const img = new Image();
  img.crossOrigin = 'anonymous'; // or the pixels couldn't be read back
  img.onerror = () => { if (src === shown) paint(null); };
  img.onload = () => {
    if (src !== shown) return;
    try {
      const canvas = document.createElement('canvas');
      canvas.width = SIZE;
      canvas.height = SIZE;
      const ctx = canvas.getContext('2d', { willReadFrequently: true });
      ctx.drawImage(img, 0, 0, SIZE, SIZE);
      paint(huesOf(ctx.getImageData(0, 0, SIZE, SIZE).data));
    } catch { paint(null); }
  };
  img.src = src;
}

export function startAmbient() {
  onPlayerChange(follow);
  follow();
  const lights = document.querySelectorAll('#ambient i');
  let moved = 0; // seconds of drifting so far
  setInterval(() => {
    // Nobody watches the light drift behind another window.
    if (root.dataset.glass !== 'on' || !animating() || document.hidden || !document.hasFocus()) return;
    if (root.classList.contains('has-backdrop')) return;
    moved += MOVE_EVERY_MS / 1000;
    LIGHTS.forEach(({ x, y, dx, dy, seconds }, i) => {
      const at = (1 - Math.cos((moved / seconds) * 2 * Math.PI)) / 2;
      lights[i].style.transform = `translate(${x + dx * at}vmax, ${y + dy * at}vmax) scale(${2 + at * 0.3})`;
    });
  }, MOVE_EVERY_MS);
}
