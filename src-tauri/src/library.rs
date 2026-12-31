//! Folder scanning, tag reading and the artwork thumbnail cache.
use crate::model::Track;
use lofty::{
    file::{AudioFile, TaggedFileExt},
    tag::{Accessor, ItemKey},
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const EXTENSIONS: &[&str] = &["mp3", "flac", "ogg", "wav", "m4a", "aac", "aif", "aiff"];
const THUMB_SIZE: u32 = 320;

/// Stable FNV-1a hash, used for track ids and thumbnail names.
pub fn hash(bytes: &[u8]) -> String {
    let h = bytes.iter().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{h:016x}")
}

fn audio_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        // file_type() does not follow symlinks, so link cycles cannot recurse forever.
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            audio_files(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        {
            out.push(path);
        }
    }
}

fn thumbnail(data: &[u8], cache: &Path) -> Option<String> {
    let file = cache.join(format!("{}.jpg", hash(data)));
    if !file.exists() {
        let img = image::load_from_memory(data).ok()?;
        img.thumbnail(THUMB_SIZE, THUMB_SIZE).to_rgb8().save(&file).ok()?;
    }
    Some(file.to_string_lossy().into_owned())
}

/// A cover.jpg / folder.png next to the file, for untagged libraries.
fn folder_art(dir: &Path) -> Option<Vec<u8>> {
    ["cover", "folder", "front"]
        .iter()
        .flat_map(|n| ["jpg", "jpeg", "png"].map(|e| dir.join(format!("{n}.{e}"))))
        .find_map(|p| fs::read(p).ok())
}

fn read_track(path: &Path, cache: &Path, added: u64) -> Option<Track> {
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let text = |v: Option<std::borrow::Cow<'_, str>>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let art = tag
        .and_then(|t| t.pictures().first())
        .and_then(|p| thumbnail(p.data(), cache))
        .or_else(|| folder_art(path.parent()?).and_then(|d| thumbnail(&d, cache)));
    let path_str = path.to_string_lossy().into_owned();
    Some(Track {
        id: hash(path_str.as_bytes()),
        title: text(tag.and_then(|t| t.title())).unwrap_or(stem),
        artist: text(tag.and_then(|t| t.artist())).unwrap_or_else(|| "Unknown artist".into()),
        album: text(tag.and_then(|t| t.album())).unwrap_or_else(|| "Unknown album".into()),
        track_no: tag.and_then(|t| t.track()).unwrap_or(0),
        duration_ms: tagged.properties().duration().as_millis() as u64,
        gain_db: tag
            .and_then(|t| t.get_string(ItemKey::ReplayGainTrackGain))
            .and_then(|s| s.trim().trim_end_matches("dB").trim_end_matches("db").trim().parse().ok()),
        art,
        added,
        path: path_str,
    })
}

/// Rescan all folders. Known tracks keep their original "added" time.
pub fn scan(folders: &[String], previous: &[Track], cache: &Path) -> Vec<Track> {
    let _ = fs::create_dir_all(cache);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let added: HashMap<&str, u64> = previous.iter().map(|t| (t.path.as_str(), t.added)).collect();
    let mut files = Vec::new();
    folders.iter().for_each(|f| audio_files(Path::new(f), &mut files));
    let mut seen = HashSet::new();
    let mut tracks: Vec<Track> = files
        .iter()
        .filter(|p| seen.insert(p.to_path_buf()))
        .filter_map(|p| read_track(p, cache, *added.get(p.to_string_lossy().as_ref()).unwrap_or(&now)))
        .collect();
    tracks.sort_by_cached_key(|t| (t.artist.to_lowercase(), t.album.to_lowercase(), t.track_no, t.title.to_lowercase()));
    tracks
}

pub fn cache_size(cache: &Path) -> u64 {
    fs::read_dir(cache)
        .map(|d| d.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0)
}
