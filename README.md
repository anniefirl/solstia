# Solstia

A light desktop music player for your own music files, with Discord Rich Presence.

## Get the Windows app

**Option A: build on GitHub (nothing to install).**
1. Create a GitHub repository and upload the contents of this folder, including the `.github` folder.
2. Open **Actions → Build Solstia for Windows → Run workflow**.
3. When it finishes, download **Solstia-Windows-installer** and run the `.exe`.
   The installer is unsigned, so Windows SmartScreen will warn you (More info → Run anyway).

**Option B: build on your PC.** Install [Node.js](https://nodejs.org), [Rust](https://rustup.rs)
and the Microsoft C++ Build Tools ("Desktop development with C++"), then:

    npm ci
    npm run build      # installer appears in src-tauri/target/release/bundle/nsis
    npm run dev        # or just run it

## Set up Discord (once)
1. Go to <https://discord.com/developers/applications> → **New Application**, and name it `Solstia`.
   The name is what Discord shows after "Listening to".
2. Copy the **Application ID** into Solstia → Settings → Discord.
3. Optional: under **Rich Presence → Art Assets**, upload `src-tauri/icons/icon.png` with the key `solstia`.
   It is shown when there is no cover.
4. In Discord, keep **User Settings → Activity Privacy → share your activity** switched on.

Album covers: Discord cannot read files on your PC. Turn on **Look up cover art online** to have
Solstia find a public cover by artist and album (this sends those two names to Apple's iTunes Search).

To share the app with friends without them doing steps 1–2, set the environment variable
`SOLSTIA_DISCORD_CLIENT_ID` to your ID when building.

## Shortcuts
Space play/pause · Ctrl+←/→ previous/next · M mute · Ctrl+F search · keyboard media keys.

## Layout
    src/                 interface (plain HTML, CSS and JavaScript)
    src-tauri/src/
      player.rs          audio engine
      queue.rs           queue, shuffle, repeat
      library.rs         folder scanning, tags, cover thumbnails
      discord.rs         Rich Presence
      media.rs           media keys
      store.rs, model.rs settings and playlists on disk
      commands.rs        link between interface and engine
      lib.rs             window, tray, startup

Settings, library and playlists are stored as JSON in `%APPDATA%\app.solstia.player`.

## Status
| Stage | State |
|---|---|
| 1 Structure and interface | done |
| 2 Playback | done |
| 3 Playlists, library, search | done |
| 4 Discord Rich Presence | done; tested against a stand-in, not the real Discord client |
| 5 Settings, persistence, tray | done; tray icon menu not clicked in testing |
| 6 Optimise and polish | measured on Linux only |

**Not yet verified:** anything on Windows or macOS (including the Windows media-key code, which has
not been compiled), the real Discord client, online cover lookup, the native folder picker,
switching output devices, volume normalisation, and real hardware audio.

**Limits:** Opus and WMA files are not supported. There is no online music catalogue; Solstia plays
files you have. The queue and current song are not restored after quitting.
