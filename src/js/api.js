// The only file that knows about Tauri.
import { toast } from './util.js';

const { core, event } = window.__TAURI__;

export async function call(command, args) {
  try {
    return await core.invoke(command, args);
  } catch (error) {
    toast(String(error));
    throw error;
  }
}

export const listen = (name, handler) => event.listen(name, (e) => handler(e.payload));
export const fileUrl = (path) => core.convertFileSrc(path);
export const player = (type, extra = {}) => call('player', { action: { type, ...extra } });
