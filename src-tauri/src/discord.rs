//! Discord Rich Presence over Discord's official local IPC, on its own thread.
use crate::model::{Settings, Track};
use discord_rich_presence::{
    activity::{Activity, ActivityType, Assets, StatusDisplayType, Timestamps},
    DiscordIpc, DiscordIpcClient,
};
use std::{
    collections::HashMap,
    sync::{
        mpsc::{self, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone)]
pub struct NowPlaying {
    pub track: Track,
    pub position_ms: u64,
}

#[derive(Clone, Default)]
struct Config {
    enabled: bool,
    client_id: String,
    online_art: bool,
}

enum Msg {
    Config(Config),
    Presence(Option<NowPlaying>),
    Quit,
}

pub struct Discord {
    tx: Sender<Msg>,
    status: Arc<Mutex<String>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

fn config_of(s: &Settings) -> Config {
    Config {
        enabled: s.discord_enabled,
        client_id: s.discord_client_id.trim().to_string(),
        online_art: s.discord_online_art,
    }
}

/// Discord requires 2..=128 characters in text fields.
fn field(s: &str) -> String {
    let mut out: String = s.chars().take(128).collect();
    while out.chars().count() < 2 {
        out.push('\u{2800}');
    }
    out
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Public cover URL from Apple's search API (opt-in; Discord cannot show local files).
fn find_art(track: &Track) -> Option<String> {
    let term = encode(&format!("{} {}", track.artist, track.album));
    let url = format!("https://itunes.apple.com/search?entity=album&limit=5&term={term}");
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(4))).build().into();
    let body = agent.get(&url).call().ok()?.body_mut().read_to_string().ok()?;
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;
    // Only accept a result by the same artist, to avoid showing a wrong cover.
    json["results"].as_array()?.iter().find_map(|r| {
        let same = r["artistName"].as_str()?.eq_ignore_ascii_case(&track.artist);
        same.then(|| r["artworkUrl100"].as_str().map(|u| u.replace("100x100", "512x512")))?
    })
}

fn send(client: &mut DiscordIpcClient, now: Option<&NowPlaying>, art: Option<&str>) -> Result<(), String> {
    match now {
        None => client.clear_activity().map_err(|e| e.to_string())?,
        Some(n) => {
            let t = &n.track;
            let start = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64
                - n.position_ms as i64;
            let (title, artist, album) = (field(&t.title), field(&t.artist), field(&t.album));
            let mut times = Timestamps::new().start(start);
            if t.duration_ms > 0 {
                times = times.end(start + t.duration_ms as i64);
            }
            // "solstia" is an optional art asset uploaded to the Discord application.
            let assets = Assets::new().large_image(art.unwrap_or("solstia")).large_text(album);
            let activity = Activity::new()
                .activity_type(ActivityType::Listening)
                .status_display_type(StatusDisplayType::Name)
                .details(title)
                .state(artist)
                .assets(assets)
                .timestamps(times);
            client.set_activity(activity).map_err(|e| e.to_string())?;
        }
    }
    // Discord answers every command; reading keeps the pipe drained and surfaces errors.
    let (op, reply) = client.recv().map_err(|e| e.to_string())?;
    if op == 2 || reply["evt"] == "ERROR" {
        let msg = reply["data"]["message"].as_str().or(reply["message"].as_str());
        return Err(msg.unwrap_or("Discord rejected the request").to_string());
    }
    Ok(())
}

impl Discord {
    pub fn start(settings: &Settings) -> Self {
        let (tx, rx) = mpsc::channel::<Msg>();
        let status = Arc::new(Mutex::new(String::new()));
        let shared = status.clone();
        let mut config = config_of(settings);
        let worker = thread::spawn(move || {
            let mut client: Option<DiscordIpcClient> = None;
            let mut now: Option<NowPlaying> = None;
            let mut updated = std::time::Instant::now();
            let mut dirty = false;
            let mut art: HashMap<String, Option<String>> = HashMap::new();
            let report = |s: &str| *shared.lock().unwrap() = s.to_string();
            loop {
                // Sleep until there is news; only wake on a timer to debounce or retry.
                let msg = if dirty {
                    let wait = if client.is_none() && !report_is_fresh(&shared) { 15_000 } else { 400 };
                    rx.recv_timeout(Duration::from_millis(wait))
                } else {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                match msg {
                    Ok(Msg::Config(c)) => {
                        if c.client_id != config.client_id || !c.enabled {
                            if let Some(mut old) = client.take() {
                                let _ = send(&mut old, None, None);
                                let _ = old.close();
                            }
                        }
                        config = c;
                        report("");
                        dirty = true;
                        continue;
                    }
                    Ok(Msg::Presence(p)) => {
                        now = p;
                        updated = std::time::Instant::now();
                        report("");
                        dirty = true;
                        continue;
                    }
                    Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if !config.enabled {
                    report("Off");
                    dirty = false;
                    continue;
                }
                if config.client_id.is_empty() {
                    report("Needs an Application ID");
                    dirty = false;
                    continue;
                }
                if client.is_none() {
                    if now.is_none() {
                        report("Ready");
                        dirty = false;
                        continue;
                    }
                    let mut c = DiscordIpcClient::new(&config.client_id);
                    match c.connect() {
                        Ok(()) => client = Some(c),
                        Err(_) => {
                            report("Discord is not running. Retrying.");
                            continue;
                        }
                    }
                }
                let cover = now.as_ref().filter(|_| config.online_art).and_then(|n| {
                    let key = format!("{}\n{}", n.track.artist, n.track.album);
                    art.entry(key).or_insert_with(|| find_art(&n.track)).clone()
                });
                let current = now.as_ref().map(|n| NowPlaying {
                    track: n.track.clone(),
                    position_ms: n.position_ms + updated.elapsed().as_millis() as u64,
                });
                match send(client.as_mut().unwrap(), current.as_ref(), cover.as_deref()) {
                    Ok(()) => {
                        report(if now.is_some() { "Showing your activity" } else { "Connected" });
                        dirty = false;
                    }
                    Err(e) => {
                        report(&format!("Discord error: {e}"));
                        if let Some(mut old) = client.take() {
                            let _ = old.close();
                        }
                    }
                }
            }
            if let Some(mut c) = client.take() {
                let _ = send(&mut c, None, None);
                let _ = c.close();
            }
        });
        Self { tx, status, worker: Mutex::new(Some(worker)) }
    }

    pub fn configure(&self, settings: &Settings) {
        let _ = self.tx.send(Msg::Config(config_of(settings)));
    }

    pub fn update(&self, now: Option<NowPlaying>) {
        let _ = self.tx.send(Msg::Presence(now));
    }

    pub fn status(&self) -> String {
        self.status.lock().unwrap().clone()
    }

    /// Clear the activity before the process exits.
    pub fn shutdown(&self) {
        let _ = self.tx.send(Msg::Quit);
        if let Some(worker) = self.worker.lock().unwrap().take() {
            let _ = worker.join();
        }
    }
}

/// An empty status means "new request, not tried yet", so use the short debounce delay.
fn report_is_fresh(status: &Mutex<String>) -> bool {
    status.lock().unwrap().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fields_fit_discord_limits() {
        assert_eq!(field("A").chars().count(), 2);
        assert_eq!(field(&"é".repeat(200)).chars().count(), 128);
        assert_eq!(encode("a b&c"), "a%20b%26c");
    }
}
