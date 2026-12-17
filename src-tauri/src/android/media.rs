//! Android system media controls: the notification and lock-screen player, headset and
//! Bluetooth buttons, and audio focus (calls, other apps). The Kotlin side is `MediaHub.kt`;
//! it also runs the foreground service that keeps playback alive in the background.
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use super::Native;
use crate::commands::player::{player_next, player_play_list, player_prev, player_seek, player_toggle};
use crate::state::AppState;

/// While playing, the system's position is corrected this often.
const POSITION_TICK: Duration = Duration::from_secs(5);
const IDLE_WAIT: Duration = Duration::from_secs(3600);

pub struct Media {
    refresh: mpsc::Sender<()>,
}

/// What the notification shows; sent whenever something changes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct NowPlaying {
    /// a song is loaded (false: remove the notification)
    active: bool,
    id: String,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    position_ms: u64,
    playing: bool,
    cover: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Button {
    cmd: String,
    #[serde(default)]
    value: f64,
    /// a car list row or folder (`playId`, `browse`) or a song (`cover`)
    #[serde(default)]
    id: String,
    /// `browse` and `cover` wait for an answer under this number
    #[serde(default)]
    req: i64,
}

/// The answer to a `browse` or `cover` question from the car side (`AutoService.kt`).
#[derive(Serialize)]
struct Answer {
    req: i64,
    /// `None`: unknown folder
    items: Option<Vec<crate::carbrowse::Item>>,
    path: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
enum Command {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    SeekTo(f64),
    /// a song picked in a car list (see `crate::carbrowse`)
    PlayId(String),
}

fn command_for(b: &Button) -> Option<Command> {
    match b.cmd.as_str() {
        "play" => Some(Command::Play),
        "pause" | "stop" => Some(Command::Pause),
        "toggle" => Some(Command::Toggle),
        "next" => Some(Command::Next),
        "previous" => Some(Command::Previous),
        "seekTo" if b.value.is_finite() => Some(Command::SeekTo(b.value.max(0.0))),
        "playId" if !b.id.is_empty() => Some(Command::PlayId(b.id.clone())),
        _ => None,
    }
}

fn should_toggle(cmd: &Command, playing: bool) -> bool {
    match cmd {
        Command::Play => !playing,
        Command::Pause => playing,
        Command::Toggle => true,
        _ => false,
    }
}

fn ms(secs: f64) -> u64 {
    if secs.is_finite() && secs > 0.0 { (secs * 1000.0) as u64 } else { 0 }
}

fn run(app: &AppHandle, cmd: Command) {
    let h = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = h.state::<AppState>();
        let now = state.player.media_status();
        match cmd {
            Command::PlayId(id) => {
                let picked = {
                    let online = state.online();
                    let db = state.db();
                    crate::commands::library::library_parts(&db, &online, false)
                        .ok()
                        .and_then(|(lib, _, _)| crate::carbrowse::queue_for(&id, &lib, &db))
                };
                if let Some((ids, start)) = picked {
                    player_play_list(ids, start, false, h.clone(), state);
                }
            }
            Command::Next => player_next(h.clone(), state),
            Command::Previous => player_prev(h.clone(), state),
            Command::SeekTo(secs) => {
                let to = if now.duration > 0.0 { secs.min(now.duration) } else { secs };
                player_seek(to, h.clone(), state)
            }
            _ if should_toggle(&cmd, now.playing) => player_toggle(h.clone(), state),
            _ => {}
        }
    });
}

fn song_cover(state: &AppState, id: &str) -> Option<PathBuf> {
    crate::cover::song_cover_path(state, id)
}

fn now_playing(app: &AppHandle) -> NowPlaying {
    let state = app.state::<AppState>();
    let now = state.player.media_status();
    let song = now.id.as_deref().and_then(|id| state.db().song(id).ok().flatten());
    match (now.id, song) {
        (Some(id), Some(song)) => NowPlaying {
            active: true,
            cover: song_cover(&state, &id).map(|p| p.to_string_lossy().into_owned()),
            id,
            title: song.title,
            artist: song.artist,
            album: song.album,
            duration_ms: ms(now.duration),
            position_ms: ms(now.pos),
            playing: now.playing,
        },
        _ => NowPlaying {
            active: false,
            id: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            duration_ms: 0,
            position_ms: 0,
            playing: false,
            cover: None,
        },
    }
}

fn publisher(app: AppHandle, rx: mpsc::Receiver<()>) {
    let mut playing = false;
    let mut sent: Option<NowPlaying> = None;
    loop {
        match rx.recv_timeout(if playing { POSITION_TICK } else { IDLE_WAIT }) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while rx.try_recv().is_ok() {}
        let next = now_playing(&app);
        playing = next.playing;
        // a pause/resume or new song always goes out; a still-playing song only for its position
        if sent.as_ref() == Some(&next) {
            continue;
        }
        let Some(native) = app.try_state::<Native<tauri::Wry>>() else { continue };
        if let Err(e) = native.0.run_mobile_plugin::<serde_json::Value>("updateMedia", &next) {
            eprintln!("linger: media session: {e}");
        }
        sent = Some(next);
    }
}

/// Answers the car side: the rows of a folder, or where a song's cover is.
fn answer(app: &AppHandle, b: Button) {
    let h = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = h.state::<AppState>();
        let mut a = Answer { req: b.req, items: None, path: None };
        if b.cmd == "browse" {
            let online = state.online();
            let db = state.db();
            if let Ok((lib, _, _)) = crate::commands::library::library_parts(&db, &online, false) {
                a.items = crate::carbrowse::children(&b.id, &lib, &db);
            }
        } else {
            a.path = song_cover(&state, &b.id).map(|p| p.to_string_lossy().into_owned());
        }
        let Some(native) = h.try_state::<Native<tauri::Wry>>() else { return };
        if let Err(e) = native.0.run_mobile_plugin::<()>("mediaAnswer", &a) {
            eprintln!("linger: car browse: {e}");
        }
    });
}

/// Waits for the next button press from Android, one at a time.
fn listener(app: AppHandle) {
    loop {
        let Some(native) = app.try_state::<Native<tauri::Wry>>() else { return };
        match native.0.run_mobile_plugin::<Button>("waitMediaCommand", ()) {
            Ok(b) if b.cmd == "browse" || b.cmd == "cover" => answer(&app, b),
            Ok(b) => {
                if let Some(cmd) = command_for(&b) {
                    run(&app, cmd);
                }
            }
            Err(e) => {
                eprintln!("linger: media buttons: {e}");
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

pub fn init(app: &AppHandle) {
    let (refresh, rx) = mpsc::channel();
    let h = app.clone();
    if std::thread::Builder::new().name("linger-media".into()).spawn(move || publisher(h, rx)).is_ok() {
        app.manage(Media { refresh });
    }
    let h = app.clone();
    let _ = std::thread::Builder::new().name("linger-media-buttons".into()).spawn(move || listener(h));
}

/// The player state changed. Never blocks, so it is safe under the player lock.
pub fn notify(app: &AppHandle) {
    if let Some(m) = app.try_state::<Media>() {
        let _ = m.refresh.send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(cmd: &str, value: f64) -> Button {
        Button { cmd: cmd.into(), value, id: String::new(), req: 0 }
    }

    #[test]
    fn buttons_map_to_player_commands() {
        assert_eq!(command_for(&b("play", 0.0)), Some(Command::Play));
        assert_eq!(command_for(&b("stop", 0.0)), Some(Command::Pause));
        assert_eq!(command_for(&b("seekTo", 12.5)), Some(Command::SeekTo(12.5)));
        assert_eq!(command_for(&b("seekTo", -3.0)), Some(Command::SeekTo(0.0)));
        assert_eq!(command_for(&b("seekTo", f64::NAN)), None);
        assert_eq!(command_for(&b("rewind", 0.0)), None);
        assert_eq!(command_for(&b("playId", 0.0)), None);
        let mut p = b("playId", 0.0);
        p.id = "0123@songs".into();
        assert_eq!(command_for(&p), Some(Command::PlayId("0123@songs".into())));
    }

    #[test]
    fn play_and_pause_do_not_flip_the_wrong_way() {
        assert!(!should_toggle(&Command::Play, true));
        assert!(should_toggle(&Command::Pause, true));
        assert!(!should_toggle(&Command::Pause, false));
    }
}
