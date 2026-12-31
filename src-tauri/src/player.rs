//! Audio engine. Owns the output device and the queue on one thread; everything else
//! talks to it through commands and receives state through a single callback.
use crate::{
    model::{Repeat, Track},
    queue::Queue,
    store::Store,
};
use rodio::{
    cpal::{
        self,
        traits::{DeviceTrait, HostTrait},
    },
    source::EmptyCallback,
    Decoder, OutputStream, OutputStreamBuilder, Sink,
};
use serde::Serialize;
use std::{
    fs::File,
    io::BufReader,
    sync::{
        mpsc::{self, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

/// Release the audio device after this long paused, so idle CPU goes to zero.
const IDLE_RELEASE: Duration = Duration::from_secs(20);
const UPCOMING_LIMIT: usize = 100;

pub enum Cmd {
    Play { ids: Vec<String>, start: usize },
    Toggle,
    Resume,
    Pause,
    Stop,
    Next,
    Prev,
    Seek(u64),
    SeekBy(i64),
    Volume(f32),
    Mute(bool),
    Shuffle(bool),
    Repeat(Repeat),
    QueueAdd(String),
    QueueRemove(usize),
    QueueJump(usize),
    /// Settings or library changed.
    Refresh,
    ReopenOutput,
    Ended(u64),
}

#[derive(Clone, Default, Serialize)]
pub struct Snapshot {
    pub track: Option<Track>,
    pub playing: bool,
    pub position_ms: u64,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub upcoming: Vec<String>,
    pub error: Option<String>,
    #[serde(skip)]
    taken: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Change {
    /// Track, play state or position changed: tell media controls and Discord.
    Playback,
    /// Volume, queue and other details: only the UI cares.
    Other,
}

#[derive(Clone)]
pub struct Player {
    tx: Sender<Cmd>,
    snapshot: Arc<Mutex<Snapshot>>,
}

pub fn output_devices() -> Vec<String> {
    cpal::default_host()
        .output_devices()
        .map(|d| d.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

struct Output {
    sink: Sink,
    _stream: OutputStream,
}

fn open_output(wanted: Option<&str>, tx: &Sender<Cmd>) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = wanted
        .and_then(|w| host.output_devices().ok()?.find(|d| d.name().ok().as_deref() == Some(w)))
        .or_else(|| host.default_output_device())
        .ok_or("No audio output device found")?;
    let tx = tx.clone();
    let mut stream = OutputStreamBuilder::from_device(device)
        .map_err(|e| format!("Audio device error: {e}"))?
        .with_error_callback(move |e| {
            if matches!(e, cpal::StreamError::DeviceNotAvailable) {
                let _ = tx.send(Cmd::ReopenOutput);
            }
        })
        .open_stream_or_fallback()
        .map_err(|e| format!("Could not open audio output: {e}"))?;
    stream.log_on_drop(false);
    Ok(Output { sink: Sink::connect_new(stream.mixer()), _stream: stream })
}

struct Engine {
    store: Arc<Mutex<Store>>,
    tx: Sender<Cmd>,
    queue: Queue,
    out: Option<Output>,
    device: Option<String>,
    track: Option<Track>,
    playing: bool,
    /// Position to use while no source is loaded.
    parked_ms: u64,
    /// Identifies the loaded source, so late "ended" callbacks are ignored.
    generation: u64,
    volume: f32,
    muted: bool,
    error: Option<String>,
}

impl Engine {
    fn position(&self) -> u64 {
        match &self.out {
            Some(o) if !o.sink.empty() => o.sink.get_pos().as_millis() as u64,
            _ => self.parked_ms,
        }
    }

    fn gain(&self) -> f32 {
        if self.muted {
            return 0.0;
        }
        let normalize = self.store.lock().unwrap().settings.normalize_volume;
        let db = self.track.as_ref().and_then(|t| t.gain_db).filter(|_| normalize);
        // Squared slider value sounds roughly linear to the ear.
        self.volume * self.volume * db.map_or(1.0, |db| 10f32.powf(db / 20.0).min(1.0))
    }

    fn release(&mut self) {
        self.parked_ms = self.position();
        self.generation += 1;
        self.out = None;
    }

    /// Decode the current track and start (or cue) it at `at_ms`.
    fn load(&mut self, at_ms: u64) -> Result<(), String> {
        let path = self.track.as_ref().ok_or("Nothing to play")?.path.clone();
        let file = File::open(&path).map_err(|e| format!("Cannot open {path}: {e}"))?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let source = Decoder::builder()
            .with_data(BufReader::new(file))
            .with_byte_len(len)
            .with_seekable(true)
            .build()
            .map_err(|e| format!("Cannot play {path}: {e}"))?;
        self.generation += 1;
        // A fresh sink per track resets position and drops the old source cleanly.
        let out = match self.out.take() {
            Some(mut o) => {
                o.sink = Sink::connect_new(o._stream.mixer());
                o
            }
            None => open_output(self.device.as_deref(), &self.tx)?,
        };
        out.sink.set_volume(self.gain());
        if !self.playing {
            out.sink.pause();
        }
        out.sink.append(source);
        let (tx, generation) = (self.tx.clone(), self.generation);
        out.sink.append(EmptyCallback::new(Box::new(move || {
            let _ = tx.send(Cmd::Ended(generation));
        })));
        if at_ms > 0 {
            let _ = out.sink.try_seek(Duration::from_millis(at_ms));
        }
        self.parked_ms = at_ms;
        self.out = Some(out);
        Ok(())
    }

    /// Start the queue's current track, skipping over files that fail.
    fn start_current(&mut self) {
        let attempts = self.queue.upcoming(UPCOMING_LIMIT).len() + 1;
        for _ in 0..attempts {
            let track = self.queue.current().and_then(|id| self.store.lock().unwrap().track(id).cloned());
            if let Some(track) = track {
                let id = track.id.clone();
                self.track = Some(track);
                self.playing = true;
                self.parked_ms = 0;
                match self.load(0) {
                    Ok(()) => {
                        self.store.lock().unwrap().record_play(&id);
                        return;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            if self.queue.next(false).is_none() {
                break;
            }
        }
        self.stop();
    }

    fn stop(&mut self) {
        self.release();
        self.track = None;
        self.playing = false;
        self.parked_ms = 0;
    }

    fn set_playing(&mut self, playing: bool) {
        if self.track.is_none() || playing == self.playing {
            return;
        }
        self.playing = playing;
        match &self.out {
            Some(o) if !o.sink.empty() => {
                if playing {
                    o.sink.play()
                } else {
                    o.sink.pause()
                }
            }
            _ if playing => {
                if let Err(e) = self.load(self.parked_ms) {
                    self.error = Some(e);
                    self.playing = false;
                }
            }
            _ => {}
        }
    }

    fn seek(&mut self, ms: u64) {
        let Some(duration) = self.track.as_ref().map(|t| t.duration_ms) else { return };
        let ms = ms.min(duration.saturating_sub(250));
        match &self.out {
            Some(o) if !o.sink.empty() => {
                if o.sink.try_seek(Duration::from_millis(ms)).is_err() {
                    // Some formats cannot seek backwards in place; reload instead.
                    if let Err(e) = self.load(ms) {
                        self.error = Some(e);
                    }
                }
                self.parked_ms = ms;
            }
            _ => self.parked_ms = ms,
        }
    }

    fn handle(&mut self, cmd: Cmd) -> Option<Change> {
        use Change::*;
        Some(match cmd {
            Cmd::Play { ids, start } => {
                self.queue.play(ids, start);
                self.start_current();
                Playback
            }
            Cmd::Toggle => {
                if self.track.is_none() {
                    return None;
                }
                self.set_playing(!self.playing);
                Playback
            }
            Cmd::Resume => {
                self.set_playing(true);
                Playback
            }
            Cmd::Pause => {
                self.set_playing(false);
                Playback
            }
            Cmd::Stop => {
                self.queue.clear();
                self.stop();
                Playback
            }
            Cmd::Next => {
                if self.queue.next(false).is_some() {
                    self.start_current();
                }
                Playback
            }
            Cmd::Prev => {
                if self.position() > 3000 {
                    self.seek(0);
                } else if self.queue.prev().is_some() {
                    self.start_current();
                }
                Playback
            }
            Cmd::Seek(ms) => {
                self.seek(ms);
                Playback
            }
            Cmd::SeekBy(delta) => {
                self.seek(self.position().saturating_add_signed(delta));
                Playback
            }
            Cmd::Ended(generation) => {
                if generation != self.generation {
                    return None;
                }
                if self.queue.next(true).is_some() {
                    self.start_current();
                } else {
                    // End of queue: keep the last track on screen, parked at the start.
                    self.playing = false;
                    self.release();
                    self.parked_ms = 0;
                }
                Playback
            }
            Cmd::Volume(v) => {
                self.volume = v.clamp(0.0, 1.0);
                self.muted = false;
                self.apply_volume();
                Other
            }
            Cmd::Mute(m) => {
                self.muted = m;
                self.apply_volume();
                Other
            }
            Cmd::Shuffle(on) => {
                self.queue.set_shuffle(on);
                self.store.lock().unwrap().settings.shuffle = on;
                self.store.lock().unwrap().save_settings();
                Other
            }
            Cmd::Repeat(r) => {
                self.queue.repeat = r;
                let mut store = self.store.lock().unwrap();
                store.settings.repeat = r;
                store.save_settings();
                Other
            }
            Cmd::QueueAdd(id) => {
                if self.track.is_none() {
                    self.queue.play(vec![id], 0);
                    self.start_current();
                    Playback
                } else {
                    self.queue.add(id);
                    Other
                }
            }
            Cmd::QueueRemove(i) => {
                self.queue.remove_upcoming(i);
                Other
            }
            Cmd::QueueJump(i) => {
                if self.queue.jump(i).is_some() {
                    self.start_current();
                }
                Playback
            }
            Cmd::Refresh => {
                let device = self.store.lock().unwrap().settings.output_device.clone();
                if device != self.device {
                    self.device = device;
                    return self.handle(Cmd::ReopenOutput);
                }
                self.apply_volume();
                Other
            }
            Cmd::ReopenOutput => {
                let at = self.position();
                self.release();
                if self.playing {
                    if let Err(e) = self.load(at) {
                        self.error = Some(e);
                        self.playing = false;
                    }
                }
                Playback
            }
        })
    }

    fn apply_volume(&mut self) {
        let gain = self.gain();
        if let Some(o) = &self.out {
            o.sink.set_volume(gain);
        }
    }

    fn snapshot(&mut self) -> Snapshot {
        Snapshot {
            track: self.track.clone(),
            playing: self.playing,
            position_ms: self.position(),
            volume: self.volume,
            muted: self.muted,
            shuffle: self.queue.shuffle,
            repeat: self.queue.repeat,
            upcoming: self.queue.upcoming(UPCOMING_LIMIT),
            error: self.error.take(),
            taken: Some(Instant::now()),
        }
    }
}

impl Player {
    pub fn start(store: Arc<Mutex<Store>>, mut on_change: impl FnMut(&Snapshot, Change) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let (volume, muted, device, queue) = {
            let s = &store.lock().unwrap().settings;
            let mut queue = Queue::default();
            (queue.shuffle, queue.repeat) = (s.shuffle, s.repeat);
            (s.volume, s.muted, s.output_device.clone(), queue)
        };
        let snapshot = Arc::new(Mutex::new(Snapshot {
            volume,
            muted,
            shuffle: queue.shuffle,
            repeat: queue.repeat,
            ..Snapshot::default()
        }));
        let shared = snapshot.clone();
        let engine_tx = tx.clone();
        thread::spawn(move || {
            let mut engine = Engine {
                store,
                tx: engine_tx,
                queue,
                out: None,
                device,
                track: None,
                playing: false,
                parked_ms: 0,
                generation: 0,
                volume,
                muted,
                error: None,
            };
            let mut volume_dirty = false;
            loop {
                let idle = !engine.playing && engine.out.is_some();
                let cmd = if idle || volume_dirty {
                    rx.recv_timeout(if volume_dirty { Duration::from_secs(1) } else { IDLE_RELEASE })
                } else {
                    rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                match cmd {
                    Ok(cmd) => {
                        volume_dirty |= matches!(cmd, Cmd::Volume(_) | Cmd::Mute(_));
                        if let Some(change) = engine.handle(cmd) {
                            let snap = engine.snapshot();
                            *shared.lock().unwrap() = snap.clone();
                            on_change(&snap, change);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        // Save the volume once the slider has settled, not on every step.
                        if volume_dirty {
                            let mut s = engine.store.lock().unwrap();
                            s.settings.volume = engine.volume;
                            s.settings.muted = engine.muted;
                            s.save_settings();
                            volume_dirty = false;
                        } else {
                            engine.release();
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        Self { tx, snapshot }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    /// Last published state, with the position advanced to now.
    pub fn snapshot(&self) -> Snapshot {
        let mut snap = self.snapshot.lock().unwrap().clone();
        if let Some(taken) = snap.taken.filter(|_| snap.playing) {
            snap.position_ms += taken.elapsed().as_millis() as u64;
        }
        snap.error = None;
        snap
    }
}
