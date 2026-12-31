import { call, listen, player } from './api.js';
import { state, loadAll, setNow } from './state.js';
import { closeMenu } from './components.js';
import { drawPlayer, syncClock } from './playerbar.js';
import { applyTheme, settingsView } from './settings.js';
import { VIEWS } from './views.js';
import { h, icon, toast } from './util.js';

const $ = (id) => document.getElementById(id);
const route = () => (location.hash.slice(1) || 'home').split('/');

function drawNav() {
  const [current, arg] = route();
  const link = (name, label, glyph, active = current === name) =>
    h('button', { class: `nav${active ? ' active' : ''}`, title: label, onclick: () => (location.hash = `#${name}`) },
      icon(glyph), h('span', null, label));
  $('nav').replaceChildren(
    link('home', 'Home', 'home'), link('search', 'Search', 'search'),
    link('library', 'Your Library', 'library'), link('playlists', 'Playlists', 'playlist'));
  $('side-playlists').replaceChildren(...state.playlists.map((p) =>
    link(`playlist/${p.id}`, p.name, 'note', arg === p.id)));
  $('nav-bottom').replaceChildren(link('settings', 'Settings', 'settings'));
}

function draw({ keepScroll = false } = {}) {
  const [name, arg] = route();
  const main = $('main');
  const top = main.scrollTop;
  main.onscroll = main.onresize = null;
  closeMenu();
  const view = name === 'settings' ? settingsView : (VIEWS[name] ?? VIEWS.home);
  main.replaceChildren(h('div', { class: 'view' }, view(arg)));
  main.scrollTop = keepScroll ? top : 0;
  drawNav();
}

function markCurrent() {
  for (const row of document.querySelectorAll('#main .row')) {
    row.classList.toggle('current', row.dataset.id === state.now.track?.id);
  }
}

function onPlayer(now) {
  if (now.error) toast(now.error);
  setNow(now);
  drawPlayer();
  markCurrent();
}

const redraw = () => draw({ keepScroll: true });
window.addEventListener('hashchange', () => draw());
window.addEventListener('resize', () => $('main').onresize?.());
document.addEventListener('redraw', redraw);
document.addEventListener('playlists', redraw);
document.addEventListener('visibilitychange', syncClock);
document.addEventListener('pointerdown', (e) => { if (!e.target.closest('.menu')) closeMenu(); });
document.addEventListener('contextmenu', (e) => e.preventDefault());

document.addEventListener('keydown', (e) => {
  if (e.target.closest('input, select, dialog, button, [tabindex]')) return;
  const ctrl = e.ctrlKey || e.metaKey;
  if (e.code === 'Space') player('toggle');
  else if (ctrl && e.code === 'ArrowRight') player('next');
  else if (ctrl && e.code === 'ArrowLeft') player('prev');
  else if (e.code === 'KeyM') player('mute', { on: !state.now.muted });
  else if (ctrl && e.code === 'KeyF') location.hash = '#search';
  else return;
  e.preventDefault();
});

await listen('player', onPlayer);
await listen('history', ({ recent, plays }) => {
  Object.assign(state, { recent, plays });
  if (route()[0] === 'home') redraw();
});
await listen('library', async () => { await loadAll(); redraw(); });
await loadAll();
applyTheme();
onPlayer(await call('player_state'));
draw();
