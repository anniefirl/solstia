import { fileUrl, player } from './api.js';
import { state, editPlaylist } from './state.js';
import { h, icon, time, toast } from './util.js';

export function art(track, extra = '') {
  const placeholder = () => h('div', { class: `art ${extra}` }, icon('note'));
  if (!track?.art) return placeholder();
  const img = h('img', { class: `art ${extra}`, src: fileUrl(track.art), alt: '', loading: 'lazy', decoding: 'async' });
  img.addEventListener('error', () => img.replaceWith(placeholder()), { once: true });
  return img;
}

export const playList = (tracks, start = 0) =>
  tracks.length && player('play', { ids: tracks.map((t) => t.id), start });

export function card(title, subtitle, track, onclick) {
  return h('button', { class: 'card', onclick, title },
    art(track), h('b', null, title), h('small', null, subtitle));
}

export const trackCards = (tracks) =>
  h('div', { class: 'cards' }, tracks.map((t, i) => card(t.title, t.artist, t, () => playList(tracks, i))));

export function empty(title, text, button) {
  return h('div', { class: 'empty' }, h('h2', { style: 'margin:0' }, title), h('p', null, text), button);
}

export function closeMenu() {
  document.querySelector('.menu')?.remove();
}

export function menu(anchor, items) {
  closeMenu();
  const el = h('div', { class: 'menu' }, items.map(([label, run]) =>
    h('button', { onclick: () => { closeMenu(); run(); } }, label)));
  document.body.append(el);
  const box = anchor.getBoundingClientRect();
  el.style.left = `${Math.max(8, box.right - el.offsetWidth)}px`;
  el.style.top = `${Math.min(box.bottom + 4, innerHeight - el.offsetHeight - 8)}px`;
}

export function ask(title, value = '', { confirm = 'Save', input = true } = {}) {
  return new Promise((resolve) => {
    const field = input ? h('input', { type: 'text', value, maxLength: 80, 'aria-label': title }) : null;
    const dialog = h('dialog', null,
      h('form', { method: 'dialog' },
        h('b', null, title), field ?? h('p', { class: 'sub', style: 'margin:8px 0 16px' }, value),
        h('div', { class: 'actions' },
          h('button', { class: 'btn', value: 'no', formNoValidate: true }, 'Cancel'),
          h('button', { class: 'btn primary', value: 'yes' }, confirm))));
    // Enter in the field should confirm, not press Cancel.
    field?.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); dialog.close('yes'); }
    });
    dialog.addEventListener('close', () => {
      const ok = dialog.returnValue === 'yes';
      resolve(ok ? (field ? field.value.trim() : true) : null);
      dialog.remove();
    });
    document.body.append(dialog);
    dialog.showModal();
    field?.select();
  });
}

export async function newPlaylist(trackIds = []) {
  const name = await ask('New playlist', 'My playlist', { confirm: 'Create' });
  if (!name) return null;
  const id = await editPlaylist({ type: 'create', name });
  if (trackIds.length) await editPlaylist({ type: 'add', id, tracks: trackIds });
  return id;
}

function trackMenu(anchor, track, playlist, index) {
  const addTo = () => menu(anchor, [
    ['New playlist…', () => newPlaylist([track.id])],
    ...state.playlists.map((p) => [p.name, async () => {
      await editPlaylist({ type: 'add', id: p.id, tracks: [track.id] });
      toast(`Added to ${p.name}`);
    }]),
  ]);
  const items = [
    ['Add to queue', () => { player('queueAdd', { id: track.id }); toast('Added to queue'); }],
    ['Add to playlist…', addTo],
  ];
  if (playlist) {
    const move = (to) => editPlaylist({ type: 'move', id: playlist.id, from: index, to });
    if (index > 0) items.push(['Move up', () => move(index - 1)]);
    if (index < playlist.tracks.length - 1) items.push(['Move down', () => move(index + 1)]);
    items.push(['Remove from playlist', () => editPlaylist({ type: 'remove', id: playlist.id, index })]);
  }
  menu(anchor, items);
}

const ROW = 52;

function row(tracks, i, playlist) {
  const t = tracks[i];
  // Playlist positions refer to stored ids, which may include files that are no longer present.
  const index = playlist ? playlist.tracks.indexOf(t.id) : i;
  return h('div', {
    class: `row${state.now.track?.id === t.id ? ' current' : ''}`,
    'data-id': t.id, tabIndex: 0,
    ondblclick: () => playList(tracks, i),
    onkeydown: (e) => { if (e.key === 'Enter') playList(tracks, i); },
  },
    h('button', { class: 'icon', title: 'Play', onclick: () => playList(tracks, i) }, icon('play')),
    art(t),
    h('div', { class: 'meta' }, h('div', { class: 'name' }, t.title), h('div', null, h('small', null, t.artist))),
    h('div', { class: 'alb ellipsis' }, t.album),
    h('div', { class: 'dur' }, time(t.duration_ms)),
    h('button', {
      class: 'icon', title: 'More',
      onclick: (e) => { e.stopPropagation(); trackMenu(e.currentTarget, t, playlist, index); },
    }, icon('more')));
}

// Long lists only keep the visible rows in the DOM.
export function trackList(tracks, playlist) {
  if (tracks.length <= 100) {
    return h('div', { class: 'list' }, tracks.map((_, i) => row(tracks, i, playlist)));
  }
  const list = h('div', { class: 'list virtual', style: `height:${tracks.length * ROW}px` });
  const scroller = document.getElementById('main');
  let shown = '';
  const draw = () => {
    if (!list.isConnected) return;
    const top = scroller.getBoundingClientRect().top - list.getBoundingClientRect().top;
    const first = Math.max(0, Math.floor(top / ROW) - 8);
    const last = Math.min(tracks.length, first + Math.ceil(scroller.clientHeight / ROW) + 16);
    if (shown === `${first}:${last}`) return;
    shown = `${first}:${last}`;
    list.replaceChildren(...Array.from({ length: last - first }, (_, n) => {
      const el = row(tracks, first + n, playlist);
      el.style.top = `${(first + n) * ROW}px`;
      return el;
    }));
  };
  scroller.onscroll = draw;
  scroller.onresize = draw;
  requestAnimationFrame(draw);
  return list;
}
