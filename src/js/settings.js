import { call } from './api.js';
import { state } from './state.js';
import { h, toast } from './util.js';
import { addFolder } from './views.js';

export function applyTheme() {
  const { accent, background, reduce_motion } = state.settings;
  Object.assign(document.documentElement.dataset, { accent, background });
  document.documentElement.classList.toggle('still', reduce_motion);
}

async function save(patch) {
  const previous = state.settings;
  state.settings = { ...previous, ...patch };
  applyTheme();
  try {
    await call('save_settings', { settings: state.settings });
  } catch {
    state.settings = previous;
    document.dispatchEvent(new Event('redraw'));
  }
}

const setting = (title, help, control) =>
  h('label', { class: 'setting' }, h('div', null, title, help ? h('small', null, help) : null), control);

const toggle = (key) => h('input', {
  type: 'checkbox', class: 'switch', checked: state.settings[key],
  onchange: (e) => save({ [key]: e.target.checked }),
});

const text = (key, placeholder) => h('input', {
  type: 'text', value: state.settings[key], placeholder, maxLength: 64, spellcheck: false,
  onchange: (e) => save({ [key]: e.target.value.trim() }),
});

const select = (value, options, onchange) => h('select', { onchange: (e) => onchange(e.target.value) },
  options.map(([v, label]) => h('option', { value: v, selected: v === value }, label)));

export function settingsView() {
  const s = state.settings;
  const status = h('small', null, '');
  const device = h('div');
  const cache = h('small', null, 'Calculating…');

  const refreshStatus = () => setTimeout(async () => {
    if (!status.isConnected) return;
    status.textContent = `Status: ${(await call('discord_status')) || 'Updating…'}`;
    refreshStatus();
  }, status.textContent ? 2000 : 200);
  refreshStatus(); // Stops as soon as you leave this page.

  call('output_devices').then((names) => device.replaceChildren(select(s.output_device ?? '',
    [['', 'System default'], ...names.map((n) => [n, n])],
    (v) => save({ output_device: v || null }))));
  call('cache_size').then((bytes) => { cache.textContent = `${bytes < 1048576 ? `${Math.ceil(bytes / 1024)} KB` : `${(bytes / 1048576).toFixed(1)} MB`} of artwork thumbnails`; });

  return [h('div', { class: 'settings' },
    h('h1', null, 'Settings'),
    h('h2', null, 'General'),
    setting('Your name', 'Used in the welcome message.', text('display_name', 'Optional')),
    setting('Launch on startup', 'Starts quietly in the tray when you sign in.', toggle('launch_on_startup')),
    setting('Minimize to system tray', 'Closing or minimizing unloads the window and keeps the music playing.', toggle('minimize_to_tray')),

    h('h2', null, 'Discord'),
    setting('Rich Presence', status, toggle('discord_enabled')),
    setting('Application ID', 'Create an application named “Solstia” at discord.com/developers/applications and paste its ID.', text('discord_client_id', 'e.g. 1234567890123456789')),
    setting('Look up cover art online', 'Discord cannot show files from your PC. When on, the artist and album name are sent to Apple’s iTunes Search to find a public cover.', toggle('discord_online_art')),

    h('h2', null, 'Audio'),
    setting('Output device', null, device),
    setting('Normalize volume', 'Uses ReplayGain tags, when your files have them, to even out loud tracks.', toggle('normalize_volume')),

    h('h2', null, 'Appearance'),
    setting('Accent', null, select(s.accent, [['azure', 'Azure'], ['ice', 'Ice'], ['indigo', 'Indigo']], (v) => save({ accent: v }))),
    setting('Background', null, select(s.background, [['midnight', 'Midnight blue'], ['black', 'Pure black']], (v) => save({ background: v }))),
    setting('Reduce motion', null, toggle('reduce_motion')),

    h('h2', null, 'Music folders'),
    state.folders.map((path) => h('div', { class: 'setting' }, h('div', { class: 'ellipsis' }, path),
      h('button', { class: 'btn', onclick: () => call('remove_folder', { path }) }, 'Remove'))),
    h('div', { class: 'setting' }, h('div', null, 'Add another folder'),
      h('button', { class: 'btn', onclick: (e) => addFolder(e.currentTarget) }, 'Add music folder')),

    h('h2', null, 'Cache'),
    h('div', { class: 'setting' }, h('div', null, 'Artwork cache', cache),
      h('button', {
        class: 'btn',
        onclick: async (e) => { e.currentTarget.disabled = true; await call('clear_cache'); toast('Artwork cache rebuilt'); },
      }, 'Clear and rebuild')),

    h('h2', null, 'About Solstia'),
    h('div', { class: 'setting' }, h('div', null, 'Solstia 0.1.0',
      h('small', null, 'A light music player for your own library. Built with Tauri, Rust and plain web technologies.'))),
  )];
}
