mod commands;
mod discord;
mod library;
mod media;
mod model;
mod player;
mod queue;
mod store;

use commands::{App, History};
use player::{Change, Cmd, Player, Snapshot};
use std::sync::{Arc, Mutex};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, RunEvent, WebviewWindowBuilder, WindowEvent,
};

/// Show the UI, creating it if it was unloaded to the tray.
fn show_window(app: &AppHandle) {
    let app = app.clone();
    // Building a window inside an event handler can deadlock on Windows, so defer it.
    tauri::async_runtime::spawn(async move {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let Some(config) = app.config().app.windows.first().cloned() else { return };
        if let Err(e) = WebviewWindowBuilder::from_config(&app, &config).and_then(|b| b.build()) {
            eprintln!("solstia: could not open window: {e}");
        }
    });
}

fn minimize_to_tray(app: &AppHandle) -> bool {
    app.state::<App>().store.lock().unwrap().settings.minimize_to_tray
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let menu = Menu::with_items(
        app,
        &[
            &item("open", "Open Solstia")?,
            &item("toggle", "Play / Pause")?,
            &item("next", "Next")?,
            &item("prev", "Previous")?,
            &item("quit", "Quit")?,
        ],
    )?;
    let mut tray = TrayIconBuilder::with_id("tray")
        .tooltip("Solstia")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let player = &app.state::<App>().player;
            match event.id().as_ref() {
                "open" => show_window(app),
                "toggle" => player.send(Cmd::Toggle),
                "next" => player.send(Cmd::Next),
                "prev" => player.send(Cmd::Prev),
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn run() {
    let app = tauri::Builder::default()
        // Must be first: a second launch just focuses the running player.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_window(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::Builder::new().args(["--hidden"]).build())
        .invoke_handler(tauri::generate_handler![
            commands::boot,
            commands::player_state,
            commands::player,
            commands::rescan,
            commands::add_folder,
            commands::remove_folder,
            commands::playlist,
            commands::save_settings,
            commands::output_devices,
            commands::discord_status,
            commands::cache_size,
            commands::clear_cache,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let art_dir = app.path().app_cache_dir()?.join("art");
            std::fs::create_dir_all(&art_dir)?;
            let store = Arc::new(Mutex::new(store::Store::open(app.path().app_data_dir()?)));
            let discord = Arc::new(discord::Discord::start(&store.lock().unwrap().settings));

            // The one place where playback fans out to UI, media controls and Discord.
            let (h, d, s) = (handle.clone(), discord.clone(), store.clone());
            let mut last_track = None::<String>;
            let player = Player::start(store.clone(), move |snap: &Snapshot, change| {
                let _ = h.emit("player", snap);
                if change != Change::Playback {
                    return;
                }
                media::update(&h, snap);
                // Paused or stopped clears the activity, like Spotify.
                d.update(snap.track.clone().filter(|_| snap.playing).map(|track| discord::NowPlaying {
                    track,
                    position_ms: snap.position_ms,
                }));
                let id = snap.track.as_ref().map(|t| t.id.clone());
                if id != last_track {
                    last_track = id;
                    let user = &s.lock().unwrap().user;
                    let _ = h.emit("history", History { recent: user.recent.clone(), plays: user.plays.clone() });
                }
            });

            app.manage(App { store, player: player.clone(), discord, art_dir, scanning: Mutex::new(()) });
            media::init(&handle, player);
            if let Err(e) = build_tray(&handle) {
                eprintln!("solstia: tray unavailable: {e}");
            }
            if !std::env::args().any(|a| a == "--hidden") {
                show_window(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            let app = window.app_handle();
            match event {
                WindowEvent::CloseRequested { .. } if !minimize_to_tray(app) => app.exit(0),
                // Unload the whole UI while minimised to the tray; audio lives in Rust.
                WindowEvent::Resized(_) if window.is_minimized().unwrap_or(false) && minimize_to_tray(app) => {
                    let _ = window.destroy();
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to start Solstia");

    app.run(|app, event| match event {
        // The last window closing must not stop the music.
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        RunEvent::Exit => app.state::<App>().discord.shutdown(),
        _ => {}
    });
}
