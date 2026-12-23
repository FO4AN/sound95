// Now Playing, for the Modern skin: the artwork, big, over the page, with the player
// bar still in reach underneath. The artwork breathes with the bass.

import { onLanguageChange, tr } from './i18n.js';
import { clear, el } from './dom.js';
import { icon } from './icons.js';
import { jumpTo, onPlayerChange, player } from './player.js';
import { attachVisual, drawSoft, onAudio } from './visualizer.js';
import { go, onNavigate, openTrack } from './views.js';
import { showKaraoke } from './karaoke.js';
import { currentSkin, onSkinChange } from './themes.js';
import { leave } from './motion.js';

const PULSE = 0.035;
const workspace = document.getElementById('workspace');
let open = null; // { node, render, stop }

const hugeArt = (src) => (src ? src.replace('-large.', '-t500x500.') : '');

export function closeNowPlaying() {
  if (!open) return;
  const { node, stop } = open;
  open = null;
  stop();
  workspace.inert = false;
  document.getElementById('main-window').classList.remove('now-open');
  leave(node);
}

export function toggleNowPlaying() {
  if (open) { closeNowPlaying(); return; }
  if (!player.current || currentSkin() !== 'modern') return;
  const art = el('div', { class: 'now-art' });
  const text = el('div', { class: 'now-text' });
  const canvas = el('canvas', { class: 'now-viz', ariaHidden: 'true' });
  const upNext = el('div', { class: 'now-next' });
  const close = el('button', { class: 'tool now-close', title: tr('Close'), ariaLabel: tr('Close'), onClick: closeNowPlaying }, icon('close'));
  const node = el('section', { class: 'now', ariaLabel: tr('Now Playing') }, close, art, el('div', { class: 'now-side' }, text, canvas, upNext));
  let shown = null;

  const render = () => {
    const track = player.current;
    if (!track) { closeNowPlaying(); return; }
    if (track !== shown) {
      shown = track;
      clear(art, track.artwork ? el('img', { src: hugeArt(track.artwork), alt: '' }) : icon('note'));
      clear(text,
        el('span', { class: 'now-kind' }, tr('Now Playing')),
        el('h1', {}, track.title),
        el('button', { class: 'link now-artist', disabled: !track.userUrn, onClick: () => go({ name: 'user', urn: track.userUrn }) }, track.artist),
        el('div', { class: 'now-actions' },
          el('button', { onClick: showKaraoke }, icon('mic'), tr('Karaoke')),
          el('button', { onClick: () => openTrack(track, player.queue, player.index) }, icon('note'), tr('Track Page'))));
    }
    const following = player.queue[player.index + 1];
    clear(upNext, following ? [
      el('span', { class: 'now-kind' }, tr('Up Next')),
      el('button', { class: 'now-row', onClick: () => jumpTo(player.index + 1) },
        following.artwork ? el('img', { src: following.artwork, alt: '' }) : el('span', { class: 'q-blank' }, icon('note')),
        el('span', { class: 'q-text' }, el('span', {}, following.title), el('span', { class: 'q-artist' }, following.artist))),
    ] : []);
  };

  const surface = attachVisual(canvas, { draw: drawSoft, pixel: 0.5 });
  let pulse = 0;
  const quiet = onAudio(({ bass, playing }) => {
    pulse = Math.max(playing ? bass : 0, pulse * 0.88);
    art.style.setProperty('--pulse', String(1 + pulse * PULSE));
  });
  open = { node, render, stop: () => { quiet(); surface.detach(); } };
  render();
  workspace.inert = true;
  const main = document.getElementById('main-window');
  main.classList.add('now-open');
  main.append(node);
}

onPlayerChange(() => open?.render());
onNavigate(closeNowPlaying);
onSkinChange(closeNowPlaying);
onLanguageChange(closeNowPlaying);
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && open && !document.querySelector('.scrim:not(.leaving), .menu:not(.leaving)')) closeNowPlaying();
});
