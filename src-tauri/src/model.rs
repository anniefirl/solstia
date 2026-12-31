//! Plain data types shared by all modules.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_no: u32,
    pub duration_ms: u64,
    /// Cached thumbnail file, if the track had cover art.
    pub art: Option<String>,
    /// Unix seconds when first scanned.
    pub added: u64,
    pub gain_db: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub tracks: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub display_name: String,
    pub discord_enabled: bool,
    pub discord_client_id: String,
    /// Opt-in: sends artist + album to Apple's public search API to find a cover URL.
    pub discord_online_art: bool,
    pub launch_on_startup: bool,
    pub minimize_to_tray: bool,
    pub output_device: Option<String>,
    pub normalize_volume: bool,
    pub accent: String,
    pub background: String,
    pub reduce_motion: bool,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            display_name: String::new(),
            discord_enabled: true,
            discord_client_id: option_env!("SOLSTIA_DISCORD_CLIENT_ID").unwrap_or("").into(),
            discord_online_art: false,
            launch_on_startup: false,
            minimize_to_tray: true,
            output_device: None,
            normalize_volume: false,
            accent: "azure".into(),
            background: "midnight".into(),
            reduce_motion: false,
            volume: 0.8,
            muted: false,
            shuffle: false,
            repeat: Repeat::Off,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub folders: Vec<String>,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserData {
    pub playlists: Vec<Playlist>,
    /// Newest first.
    pub recent: Vec<String>,
    pub plays: HashMap<String, u32>,
}
