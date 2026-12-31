//! Persistence: three small JSON files, written atomically.
use crate::model::{Library, Settings, Track, UserData};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

pub const RECENT_LIMIT: usize = 50;

pub struct Store {
    dir: PathBuf,
    pub settings: Settings,
    pub library: Library,
    pub user: UserData,
    index: HashMap<String, usize>,
}

fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(bytes) = fs::read(path) else { return T::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|e| {
        // Keep the unreadable file so nothing is silently lost.
        eprintln!("solstia: {} is corrupt ({e}); backing it up", path.display());
        let _ = fs::rename(path, path.with_extension("json.bak"));
        T::default()
    })
}

fn save<T: Serialize>(path: &Path, value: &T) {
    let tmp = path.with_extension("json.tmp");
    let result = serde_json::to_vec(value)
        .map_err(std::io::Error::other)
        .and_then(|bytes| fs::write(&tmp, bytes))
        .and_then(|_| fs::rename(&tmp, path));
    if let Err(e) = result {
        eprintln!("solstia: could not save {}: {e}", path.display());
    }
}

impl Store {
    pub fn open(dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&dir);
        let mut store = Self {
            settings: load(&dir.join("settings.json")),
            library: load(&dir.join("library.json")),
            user: load(&dir.join("user.json")),
            index: HashMap::new(),
            dir,
        };
        store.reindex();
        store
    }

    pub fn reindex(&mut self) {
        self.index = self.library.tracks.iter().enumerate().map(|(i, t)| (t.id.clone(), i)).collect();
    }

    pub fn track(&self, id: &str) -> Option<&Track> {
        self.index.get(id).map(|&i| &self.library.tracks[i])
    }

    pub fn record_play(&mut self, id: &str) {
        let recent = &mut self.user.recent;
        recent.retain(|r| r != id);
        recent.insert(0, id.to_string());
        recent.truncate(RECENT_LIMIT);
        *self.user.plays.entry(id.to_string()).or_insert(0) += 1;
        self.save_user();
    }

    pub fn save_settings(&self) {
        save(&self.dir.join("settings.json"), &self.settings);
    }
    pub fn save_library(&self) {
        save(&self.dir.join("library.json"), &self.library);
    }
    pub fn save_user(&self) {
        save(&self.dir.join("user.json"), &self.user);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_and_recovers_from_corruption() {
        let dir = std::env::temp_dir().join(format!("solstia-store-{}", std::process::id()));
        let mut s = Store::open(dir.clone());
        s.settings.volume = 0.25;
        s.save_settings();
        s.record_play("a");
        s.record_play("b");
        s.record_play("a");
        let s = Store::open(dir.clone());
        assert_eq!(s.settings.volume, 0.25);
        assert_eq!(s.user.recent, ["a", "b"]);
        assert_eq!(s.user.plays["a"], 2);
        fs::write(dir.join("settings.json"), "{oops").unwrap();
        assert_eq!(Store::open(dir.clone()).settings.volume, 0.8);
        assert!(dir.join("settings.json.bak").exists());
        let _ = fs::remove_dir_all(dir);
    }
}
