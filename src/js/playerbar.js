import { player } from './api.js';
import { state, position, tracksFor } from './state.js';
import { art } from './components.js';
import { h, icon, time } from './util.js';

const $ = (id) => document.getElementById(id);
const button = (name, title, onclick, extra = '') =>
  h('button', { class: `icon ${extra}`, title, 'aria-label': title, onclick }, icon(name));
const setIcon = (el, name) => el.replaceChildren(icon(name));
const fill = (input) => input.style.setProperty('--fill', `${(input.value / input.max) * 100 || 0}%`);

let ui, dragging = false, timer = null, shownTrack;

function build() {
  const now = h('div', { class: 'now' });
  const shuffle = button('shuffle', 'Shuffle', () => player('shuffle', { on: !state.now.shuffle }));
  const play = button('play', 'Play / Pause (Space)', () => player('toggle'), 'play');
  const repeat = button('repeat', 'Repeat', () => {
    const mode = { off: 'all', all: 'one', one: 'off' }[state.now.repeat];
    player('repeat', { mode });
  });
  const elapsed = h('span', null, '0:00');
  const total = h('span', null, '0:00');
  const seek = h('input', {
    type: 'range', min: 0, max: 1, value: 0, 'aria-label': 'Seek',
    oninput: () => { dragging = true; elapsed.textContent = time(seek.value); fill(seek); },
    onchange: () => { dragging = false; player('seek', { ms: Math.round(seek.value) }); },
  });
  const mute = button('volume', 'Mute (M)', () => player('mute', { on: !state.now.muted }));
  const volume = h('input', {
    type: 'range', min: 0, max: 1, step: 0.01, 'aria-label': 'Volume',
    oninput: () => { fill(volume); player('volume', { value: Number(volume.value) }); },
  });
  const queueButton = button('queue', 'Queue', () => { $('queue').hidden = !$('queue').hidden; queueButton.classList.toggle('on'); drawQueue(); });
  $('player').append(now,
    h('div', { class: 'center' },
      h('div', { class: 'buttons' }, shuffle, button('prev', 'Previous', () => player('prev')), play,
        button('next', 'Next', () => player('next')), repeat),
      h('div', { class: 'seek' }, elapsed, seek, total)),
    h('div', { class: 'right' }, queueButton, mute, volume));
  ui = { now, shuffle, play, repeat, seek, elapsed, total, mute, volume };
}

function tick() {
  if (dragging) return;
  const ms = position();
  ui.seek.value = ms;
  ui.elapsed.textContent = time(ms);
  fill(ui.seek);
}

// The clock only runs while music plays and the window is visible.
export function syncClock() {
  clearInterval(timer);
  timer = null;
  tick();
  if (state.now.playing && !document.hidden) timer = setInterval(tick, 500);
}

export function drawQueue() {
  const panel = $('queue');
  if (panel.hidden) return;
  const tracks = tracksFor(state.now.upcoming);
  panel.replaceChildren(h('h2', null, 'Up next'),
    ...(tracks.length
      ? tracks.map((t, i) => h('div', { class: 'row', title: 'Play now', onclick: () => player('queueJump', { index: i }) },
          art(t),
          h('div', { class: 'meta' }, h('div', null, t.title), h('div', null, h('small', null, t.artist))),
          button('close', 'Remove', (e) => { e.stopPropagation(); player('queueRemove', { index: i }); })))
      : [h('p', { class: 'sub' }, 'The queue is empty.')]));
}

export function drawPlayer() {
  if (!ui) build();
  const n = state.now;
  const t = n.track;
  // Rebuild the artwork only when the track changes.
  const key = t ? `${t.id}:${t.art}` : '';
  if (key !== shownTrack) {
    shownTrack = key;
    ui.now.replaceChildren(art(t), h('div', null,
      h('b', { title: t?.title ?? '' }, t?.title ?? 'Nothing playing'),
      h('small', null, t ? `${t.artist} · ${t.album}` : 'Pick a song to begin')));
    document.title = t ? `${t.title} · Solstia` : 'Solstia';
  }
  setIcon(ui.play, n.playing ? 'pause' : 'play');
  ui.shuffle.classList.toggle('on', n.shuffle);
  setIcon(ui.repeat, n.repeat === 'one' ? 'repeatOne' : 'repeat');
  ui.repeat.classList.toggle('on', n.repeat !== 'off');
  ui.repeat.title = `Repeat: ${n.repeat}`;
  setIcon(ui.mute, n.muted || n.volume === 0 ? 'mute' : 'volume');
  if (document.activeElement !== ui.volume) ui.volume.value = n.muted ? 0 : n.volume;
  fill(ui.volume);
  ui.seek.max = t?.duration_ms || 1;
  ui.seek.disabled = !t;
  ui.total.textContent = time(t?.duration_ms ?? 0);
  syncClock();
  drawQueue();
}
