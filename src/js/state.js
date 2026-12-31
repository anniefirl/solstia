// UI-side copy of the data owned by Rust.
import { call } from './api.js';

export const state = {
  settings: {}, folders: [], tracks: [], byId: new Map(),
  playlists: [], recent: [], plays: {},
  now: { track: null, playing: false, position_ms: 0, upcoming: [] },
  receivedAt: 0,
};

export async function loadAll() {
  Object.assign(state, await call('boot'));
  state.byId = new Map(state.tracks.map((t) => [t.id, t]));
}

export const tracksFor = (ids) => ids.map((id) => state.byId.get(id)).filter(Boolean);

export function setNow(now) {
  state.now = now;
  state.receivedAt = performance.now();
}

export function position() {
  const { now, receivedAt } = state;
  const extra = now.playing ? performance.now() - receivedAt : 0;
  return Math.min(now.position_ms + extra, now.track?.duration_ms ?? 0);
}

export async function editPlaylist(edit) {
  const [playlists, id] = await call('playlist', { edit });
  state.playlists = playlists;
  document.dispatchEvent(new Event('playlists'));
  return id;
}
