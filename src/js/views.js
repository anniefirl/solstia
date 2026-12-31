import { call } from './api.js';
import { state, tracksFor, editPlaylist } from './state.js';
import { art, ask, card, empty, newPlaylist, playList, trackCards, trackList } from './components.js';
import { h, icon } from './util.js';

let query = '';
let libraryTab = 'songs';
const sessionSeed = Math.random();

export async function addFolder(button) {
  if (button) { button.disabled = true; button.textContent = 'Adding…'; }
  try {
    await call('add_folder');
  } finally {
    if (button?.isConnected) { button.disabled = false; button.textContent = 'Add music folder'; }
  }
}

const addButton = () =>
  h('button', { class: 'btn primary', onclick: (e) => addFolder(e.currentTarget) }, 'Add music folder');

const welcome = () => empty('Your music starts here',
  'Choose a folder with MP3, FLAC, OGG, WAV, M4A or AIFF files. Nothing is uploaded or moved.', addButton());

function greeting() {
  const hour = new Date().getHours();
  const part = hour < 5 ? 'evening' : hour < 12 ? 'morning' : hour < 18 ? 'afternoon' : 'evening';
  const name = state.settings.display_name.trim();
  return `Good ${part}${name ? `, ${name}` : ''}`;
}

const byPlays = () => state.tracks.filter((t) => state.plays[t.id])
  .sort((a, b) => state.plays[b.id] - state.plays[a.id]);

export function mixes() {
  return [
    ['Most played', byPlays().slice(0, 50)],
    ['Recently added', [...state.tracks].sort((a, b) => b.added - a.added).slice(0, 50)],
    ['Rediscover', state.tracks.filter((t) => !state.plays[t.id]).slice(0, 50)],
  ].filter(([, tracks]) => tracks.length);
}

// Local recommendations: unheard or older songs, favouring artists you play most.
function recommended() {
  const taste = {};
  for (const t of byPlays()) taste[t.artist] = (taste[t.artist] ?? 0) + state.plays[t.id];
  const heard = new Set(state.recent.slice(0, 15));
  const jitter = (t) => (parseInt(t.id.slice(-6), 16) * (sessionSeed + 1)) % 1;
  const score = (t) => Math.log1p(taste[t.artist] ?? 0) - (state.plays[t.id] ?? 0) * 0.3 + jitter(t);
  return state.tracks.filter((t) => !heard.has(t.id))
    .map((t) => [score(t), t]).sort((a, b) => b[0] - a[0]).slice(0, 12).map((x) => x[1]);
}

const coverOf = (tracks) => tracks.find((t) => t.art);
const count = (n) => `${n} song${n === 1 ? '' : 's'}`;

function home() {
  const head = h('div', null, h('h1', null, greeting()), h('div', { class: 'sub' }, 'Here is what your library has for you.'));
  if (!state.tracks.length) return [h('div', { class: 'head' }, head), welcome()];
  const recent = tracksFor(state.recent).slice(0, 6);
  const picks = recommended();
  const featured = [
    ...mixes(),
    ...state.playlists.map((p) => [p.name, tracksFor(p.tracks), p.id]),
  ].slice(0, 8);
  return [
    head,
    recent.length ? [h('h2', null, 'Recently played'), trackCards(recent)] : null,
    h('h2', null, 'Featured playlists'),
    h('div', { class: 'cards' }, featured.map(([name, tracks, id]) =>
      card(name, count(tracks.length), coverOf(tracks), () => (id ? (location.hash = `#playlist/${id}`) : playList(tracks))))),
    picks.length ? [h('h2', null, 'Recommended for you'), trackCards(picks)] : null,
  ];
}

function search() {
  const results = h('div');
  const run = () => {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) {
      results.replaceChildren(h('p', { class: 'sub' }, 'Search by song, artist or album.'));
      return;
    }
    const found = state.tracks.filter((t) => {
      const text = `${t.title} ${t.artist} ${t.album}`.toLowerCase();
      return words.every((w) => text.includes(w));
    });
    results.replaceChildren(found.length
      ? h('div', null, h('h2', null, count(found.length)), trackList(found))
      : h('p', { class: 'sub' }, `Nothing matches “${query}”.`));
  };
  let timer;
  const input = h('input', {
    type: 'search', class: 'search', placeholder: 'What do you want to hear?', value: query, 'aria-label': 'Search',
    oninput: (e) => { query = e.target.value; clearTimeout(timer); timer = setTimeout(run, 120); },
  });
  run();
  requestAnimationFrame(() => input.focus());
  return [h('h1', null, 'Search'), input, results];
}

function library() {
  const head = h('div', { class: 'head' },
    h('div', null, h('h1', null, 'Your Library'), h('div', { class: 'sub' }, count(state.tracks.length))),
    h('div', { class: 'actions' },
      h('button', { class: 'btn', onclick: () => call('rescan') }, 'Rescan'), addButton()));
  if (!state.tracks.length) return [head, welcome()];
  const tabs = h('div', { class: 'tabs' }, ['songs', 'albums', 'artists'].map((name) =>
    h('button', {
      class: `btn${libraryTab === name ? ' primary' : ''}`,
      onclick: () => { libraryTab = name; document.dispatchEvent(new Event('redraw')); },
    }, name[0].toUpperCase() + name.slice(1))));
  if (libraryTab === 'songs') return [head, tabs, trackList(state.tracks)];
  const groups = new Map();
  for (const t of state.tracks) {
    const key = libraryTab === 'albums' ? `${t.album}\u0000${t.artist}` : t.artist;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(t);
  }
  return [head, tabs, h('div', { class: 'cards' }, [...groups.values()].map((list) => {
    const first = list[0];
    const albums = libraryTab === 'albums';
    return card(albums ? first.album : first.artist, albums ? first.artist : count(list.length),
      coverOf(list), () => playList(list));
  }))];
}

function playlists() {
  const create = h('button', {
    class: 'btn primary',
    onclick: async () => { const id = await newPlaylist(); if (id) location.hash = `#playlist/${id}`; },
  }, 'New playlist');
  return [
    h('div', { class: 'head' }, h('h1', null, 'Playlists'), create),
    state.playlists.length
      ? h('div', { class: 'cards' }, state.playlists.map((p) =>
          card(p.name, count(p.tracks.length), coverOf(tracksFor(p.tracks)), () => (location.hash = `#playlist/${p.id}`))))
      : empty('No playlists yet', 'Create one, then use “⋯” on any song to add it.'),
  ];
}

function playlist(id) {
  const list = state.playlists.find((p) => p.id === id);
  if (!list) return playlists();
  const tracks = tracksFor(list.tracks);
  const rename = async () => {
    const name = await ask('Rename playlist', list.name);
    if (name) editPlaylist({ type: 'rename', id, name });
  };
  const remove = async () => {
    if (await ask(`Delete “${list.name}”?`, 'Your music files are not affected.', { confirm: 'Delete', input: false })) {
      await editPlaylist({ type: 'delete', id });
      location.hash = '#playlists';
    }
  };
  return [
    h('div', { class: 'head' },
      h('div', null, h('h1', null, list.name), h('div', { class: 'sub' }, count(tracks.length))),
      h('div', { class: 'actions' },
        h('button', { class: 'btn primary', disabled: !tracks.length, onclick: () => playList(tracks) }, icon('play'), 'Play'),
        h('button', { class: 'btn', onclick: rename }, 'Rename'),
        h('button', { class: 'btn', onclick: remove }, 'Delete'))),
    tracks.length ? trackList(tracks, list) : empty('This playlist is empty', 'Use “⋯” on any song and choose “Add to playlist”.'),
  ];
}

export const VIEWS = { home, search, library, playlists, playlist };
