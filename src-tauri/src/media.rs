//! OS media keys and "now playing" (SMTC on Windows, MPRIS on Linux, Now Playing on macOS).
use crate::player::{Cmd, Player, Snapshot};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection,
};
use std::{cell::RefCell, time::Duration};
use tauri::{AppHandle, Manager};

thread_local! {
    // The controls stay on the main thread, which every platform accepts.
    static CONTROLS: RefCell<Option<MediaControls>> = const { RefCell::new(None) };
}

#[cfg(windows)]
fn window_handle(app: &AppHandle) -> Option<*mut std::ffi::c_void> {
    // A hidden window without a webview, so media keys keep working when the UI is closed.
    let window = tauri::window::WindowBuilder::new(app, "media").visible(false).skip_taskbar(true).build().ok()?;
    window.hwnd().ok().map(|h| h.0 as _)
}

#[cfg(not(windows))]
fn window_handle(_: &AppHandle) -> Option<*mut std::ffi::c_void> {
    None
}

/// Must be called on the main thread.
pub fn init(app: &AppHandle, player: Player) {
    let hwnd = window_handle(app);
    if cfg!(windows) && hwnd.is_none() {
        return;
    }
    let config = PlatformConfig { dbus_name: "solstia", display_name: "Solstia", hwnd };
    let result = MediaControls::new(config).and_then(|mut controls| {
        let app = app.clone();
        controls.attach(move |event| {
            let cmd = match event {
                MediaControlEvent::Play => Cmd::Resume,
                MediaControlEvent::Pause => Cmd::Pause,
                MediaControlEvent::Toggle => Cmd::Toggle,
                MediaControlEvent::Next => Cmd::Next,
                MediaControlEvent::Previous => Cmd::Prev,
                MediaControlEvent::Stop => Cmd::Stop,
                MediaControlEvent::SetPosition(MediaPosition(p)) => Cmd::Seek(p.as_millis() as u64),
                MediaControlEvent::Seek(d) => Cmd::SeekBy(if d == SeekDirection::Forward { 10_000 } else { -10_000 }),
                MediaControlEvent::SeekBy(d, by) => {
                    let ms = by.as_millis() as i64;
                    Cmd::SeekBy(if d == SeekDirection::Forward { ms } else { -ms })
                }
                MediaControlEvent::Raise => return crate::show_window(&app),
                MediaControlEvent::Quit => return app.exit(0),
                _ => return,
            };
            player.send(cmd);
        })?;
        Ok(controls)
    });
    match result {
        Ok(c) => CONTROLS.with(|slot| *slot.borrow_mut() = Some(c)),
        Err(e) => eprintln!("solstia: media keys unavailable: {e:?}"),
    }
}

pub fn update(app: &AppHandle, snap: &Snapshot) {
    let snap = snap.clone();
    let _ = app.app_handle().run_on_main_thread(move || {
        CONTROLS.with(|slot| {
            let mut slot = slot.borrow_mut();
            let Some(controls) = slot.as_mut() else { return };
            let progress = Some(MediaPosition(Duration::from_millis(snap.position_ms)));
            let _ = match &snap.track {
                Some(t) => {
                    let cover = t.art.as_ref().map(|a| format!("file://{a}"));
                    let _ = controls.set_metadata(MediaMetadata {
                        title: Some(&t.title),
                        artist: Some(&t.artist),
                        album: Some(&t.album),
                        duration: Some(Duration::from_millis(t.duration_ms)),
                        cover_url: cover.as_deref(),
                    });
                    controls.set_playback(if snap.playing {
                        MediaPlayback::Playing { progress }
                    } else {
                        MediaPlayback::Paused { progress }
                    })
                }
                None => controls.set_playback(MediaPlayback::Stopped),
            };
        })
    });
}
