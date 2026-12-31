//! The bridge between the UI and the Rust modules.
use crate::{
    discord::Discord,
    library,
    model::{Playlist, Repeat, Settings, Track, UserData},
    player::{self, Cmd, Player, Snapshot},
    store::Store,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;

pub struct App {
    pub store: Arc<Mutex<Store>>,
    pub player: Player,
    pub discord: Arc<Discord>,
    pub art_dir: PathBuf,
    /// Only one scan at a time.
    pub scanning: Mutex<()>,
}

#[derive(Serialize)]
pub struct Boot {
    settings: Settings,
    folders: Vec<String>,
    tracks: Vec<Track>,
    playlists: Vec<Playlist>,
    recent: Vec<String>,
    plays: HashMap<String, u32>,
}

#[derive(Clone, Serialize)]
pub struct History {
    pub recent: Vec<String>,
    pub plays: HashMap<String, u32>,
}

#[tauri::command]
pub fn boot(app: State<App>) -> Boot {
    let s = app.store.lock().unwrap();
    let UserData { playlists, recent, plays } = s.user.clone();
    Boot {
        settings: s.settings.clone(),
        folders: s.library.folders.clone(),
        tracks: s.library.tracks.clone(),
        playlists,
        recent,
        plays,
    }
}

#[tauri::command]
pub fn player_state(app: State<App>) -> Snapshot {
    app.player.snapshot()
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    Play { ids: Vec<String>, start: usize },
    Toggle,
    Next,
    Prev,
    Stop,
    Seek { ms: u64 },
    Volume { value: f32 },
    Mute { on: bool },
    Shuffle { on: bool },
    Repeat { mode: Repeat },
    QueueAdd { id: String },
    QueueRemove { index: usize },
    QueueJump { index: usize },
}

#[tauri::command]
pub fn player(app: State<App>, action: Action) {
    app.player.send(match action {
        Action::Play { ids, start } => Cmd::Play { ids, start },
        Action::Toggle => Cmd::Toggle,
        Action::Next => Cmd::Next,
        Action::Prev => Cmd::Prev,
        Action::Stop => Cmd::Stop,
        Action::Seek { ms } => Cmd::Seek(ms),
        Action::Volume { value } => Cmd::Volume(value),
        Action::Mute { on } => Cmd::Mute(on),
        Action::Shuffle { on } => Cmd::Shuffle(on),
        Action::Repeat { mode } => Cmd::Repeat(mode),
        Action::QueueAdd { id } => Cmd::QueueAdd(id),
        Action::QueueRemove { index } => Cmd::QueueRemove(index),
        Action::QueueJump { index } => Cmd::QueueJump(index),
    });
}

fn rescan_blocking(handle: &AppHandle) {
    let app = handle.state::<App>();
    let _one = app.scanning.lock().unwrap();
    let (folders, old) = {
        let s = app.store.lock().unwrap();
        (s.library.folders.clone(), s.library.tracks.clone())
    };
    // Scan without holding the store lock so playback stays responsive.
    let tracks = library::scan(&folders, &old, &app.art_dir);
    {
        let mut s = app.store.lock().unwrap();
        s.library.tracks = tracks;
        s.reindex();
        s.save_library();
    }
    let _ = handle.emit("library", ());
}

#[tauri::command]
pub async fn rescan(handle: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || rescan_blocking(&handle)).await.map_err(|e| e.to_string())
}

pub fn add_folder_path(app: &App, path: &Path) {
    let path = path.to_string_lossy().into_owned();
    let mut s = app.store.lock().unwrap();
    if !s.library.folders.contains(&path) {
        s.library.folders.push(path);
        s.save_library();
    }
}

/// Opens the system folder picker. Returns false if cancelled.
#[tauri::command]
pub async fn add_folder(handle: AppHandle) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(folder) = handle.dialog().file().blocking_pick_folder() else { return Ok(false) };
        let path = folder.into_path().map_err(|e| e.to_string())?;
        add_folder_path(&handle.state::<App>(), &path);
        rescan_blocking(&handle);
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn remove_folder(handle: AppHandle, path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        {
            let app = handle.state::<App>();
            let mut s = app.store.lock().unwrap();
            s.library.folders.retain(|f| f != &path);
            s.save_library();
        }
        rescan_blocking(&handle);
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlaylistEdit {
    Create { name: String },
    Rename { id: String, name: String },
    Delete { id: String },
    Add { id: String, tracks: Vec<String> },
    Remove { id: String, index: usize },
    Move { id: String, from: usize, to: usize },
}

fn clean_name(name: &str) -> Result<String, String> {
    let name: String = name.trim().chars().take(80).collect();
    if name.is_empty() {
        Err("Playlist name cannot be empty".into())
    } else {
        Ok(name)
    }
}

pub fn apply_edit(list: &mut Vec<Playlist>, edit: PlaylistEdit, new_id: String) -> Result<Option<String>, String> {
    let find = |list: &mut Vec<Playlist>, id: &str| {
        list.iter().position(|p| p.id == id).ok_or_else(|| "Playlist not found".to_string())
    };
    match edit {
        PlaylistEdit::Create { name } => {
            list.push(Playlist { id: new_id.clone(), name: clean_name(&name)?, tracks: vec![] });
            return Ok(Some(new_id));
        }
        PlaylistEdit::Rename { id, name } => {
            let i = find(list, &id)?;
            list[i].name = clean_name(&name)?;
        }
        PlaylistEdit::Delete { id } => {
            let i = find(list, &id)?;
            list.remove(i);
        }
        PlaylistEdit::Add { id, tracks } => {
            let i = find(list, &id)?;
            for t in tracks {
                if !list[i].tracks.contains(&t) {
                    list[i].tracks.push(t);
                }
            }
        }
        PlaylistEdit::Remove { id, index } => {
            let i = find(list, &id)?;
            if index < list[i].tracks.len() {
                list[i].tracks.remove(index);
            }
        }
        PlaylistEdit::Move { id, from, to } => {
            let i = find(list, &id)?;
            let t = &mut list[i].tracks;
            if from < t.len() && to < t.len() {
                let item = t.remove(from);
                t.insert(to, item);
            }
        }
    }
    Ok(None)
}

/// Applies an edit and returns the updated playlists (plus the new id, if any).
#[tauri::command]
pub fn playlist(app: State<App>, edit: PlaylistEdit) -> Result<(Vec<Playlist>, Option<String>), String> {
    let mut s = app.store.lock().unwrap();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let id = apply_edit(&mut s.user.playlists, edit, library::hash(&stamp.to_le_bytes()))?;
    s.save_user();
    Ok((s.user.playlists.clone(), id))
}

#[tauri::command]
pub fn save_settings(handle: AppHandle, app: State<App>, mut settings: Settings) -> Result<(), String> {
    let previous_autostart = {
        let mut s = app.store.lock().unwrap();
        // Playback fields belong to the player; don't let a stale form overwrite them.
        let c = &s.settings;
        (settings.volume, settings.muted, settings.shuffle, settings.repeat) = (c.volume, c.muted, c.shuffle, c.repeat);
        let previous = c.launch_on_startup;
        s.settings = settings.clone();
        s.save_settings();
        previous
    };
    app.discord.configure(&settings);
    app.player.send(Cmd::Refresh);
    if previous_autostart != settings.launch_on_startup {
        let auto = handle.autolaunch();
        let result = if settings.launch_on_startup { auto.enable() } else { auto.disable() };
        if let Err(e) = result {
            let mut s = app.store.lock().unwrap();
            s.settings.launch_on_startup = previous_autostart;
            s.save_settings();
            return Err(format!("Could not change launch on startup: {e}"));
        }
    }
    Ok(())
}

#[tauri::command]
pub fn output_devices() -> Vec<String> {
    player::output_devices()
}

#[tauri::command]
pub fn discord_status(app: State<App>) -> String {
    app.discord.status()
}

#[tauri::command]
pub fn cache_size(app: State<App>) -> u64 {
    library::cache_size(&app.art_dir)
}

/// Deletes cached thumbnails and rebuilds the ones still needed.
#[tauri::command]
pub async fn clear_cache(handle: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = handle.state::<App>().art_dir.clone();
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.to_string());
            }
        }
        rescan_blocking(&handle);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playlist_edits() {
        let mut l = Vec::new();
        assert!(apply_edit(&mut l, PlaylistEdit::Create { name: "  ".into() }, "1".into()).is_err());
        apply_edit(&mut l, PlaylistEdit::Create { name: " Mix ".into() }, "1".into()).unwrap();
        let add = PlaylistEdit::Add { id: "1".into(), tracks: vec!["a".into(), "b".into(), "a".into()] };
        apply_edit(&mut l, add, String::new()).unwrap();
        apply_edit(&mut l, PlaylistEdit::Move { id: "1".into(), from: 1, to: 0 }, String::new()).unwrap();
        assert_eq!((l[0].name.as_str(), l[0].tracks.join("")), ("Mix", "ba".to_string()));
        apply_edit(&mut l, PlaylistEdit::Remove { id: "1".into(), index: 0 }, String::new()).unwrap();
        assert_eq!(l[0].tracks, ["a"]);
        apply_edit(&mut l, PlaylistEdit::Delete { id: "1".into() }, String::new()).unwrap();
        assert!(l.is_empty());
    }
}
