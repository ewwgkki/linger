//! Android-only: asks for the music permission and points the library at the phone's shared storage.
use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime, State};

use crate::state::AppState;

pub mod media;

/// The phone's shared storage ("Internal storage" in the Files app).
pub const MUSIC_ROOT: &str = "/storage/emulated/0";

pub struct Native<R: Runtime>(pub(crate) PluginHandle<R>);

/// Registers `LingerPlugin.kt` from the Android project.
pub fn plugin<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("linger")
        .setup(|app, api| {
            let handle = api.register_android_plugin("io.github.ewwgkki.linger", "LingerPlugin")?;
            app.manage(Native(handle));
            Ok(())
        })
        .build()
}

#[derive(Deserialize)]
struct Access {
    granted: bool,
}

#[derive(Serialize)]
pub struct MusicAccess {
    pub granted: bool,
    /// the shared storage was just added to the library (a scan has started)
    pub added: bool,
    /// a scan has started to apply the default skipped folders
    pub cleaning: bool,
}

/// Folders of shared storage that hold recordings and system sounds, not music.
/// The ones that exist are skipped by default (once; the user can take them off the list).
const NOT_MUSIC: &[&str] = &[
    "Alarms",
    "Notifications",
    "Ringtones",
    "Recordings",
    "Call",
    "CallRecordings",
    "Call recordings",
    "Sounds",
    "Voice Recorder",
    "Record",
    "MIUI/sound_recorder",
    "Music/Recordings",
];

/// Fills in the default skipped folders the first time. Returns (first time, list not empty).
fn seed_excluded(state: &AppState) -> Result<(bool, bool), String> {
    use crate::commands::library::{excluded_setting, set_excluded};
    let db = state.db();
    if excluded_setting(&db).is_some() {
        return Ok((false, false));
    }
    let found: Vec<String> = NOT_MUSIC
        .iter()
        .map(|rel| format!("{MUSIC_ROOT}/{rel}"))
        .filter(|p| std::path::Path::new(p).is_dir())
        .collect();
    set_excluded(&db, &found).map_err(|e| e.to_string())?;
    Ok((true, !found.is_empty()))
}

/// Asks for the music permission (once; Android remembers the answer) and, when granted,
/// adds the shared storage as the library folder the first time, skipping the usual
/// recording and ringtone folders (see [`NOT_MUSIC`]).
#[tauri::command(async)]
pub fn android_music_access(app: AppHandle, state: State<'_, AppState>) -> Result<MusicAccess, String> {
    let native = app.state::<Native<tauri::Wry>>();
    let access: Access = native.0.run_mobile_plugin("requestMusicAccess", ()).map_err(|e| e.to_string())?;
    if !access.granted {
        return Ok(MusicAccess { granted: false, added: false, cleaning: false });
    }
    let (first, seeded) = seed_excluded(&state)?;
    let added = {
        let db = state.db();
        let roots = db.roots().map_err(|e| e.to_string())?;
        // only the first time: a user who removed every folder keeps it that way
        if roots.is_empty() && first {
            let root = db.add_root(MUSIC_ROOT).map_err(|e| e.to_string())?;
            let mut online = state.online();
            online.insert(root.id);
            state.set_online(online);
            true
        } else {
            false
        }
    };
    // an existing library drops the recordings and ringtones it picked up before
    let cleaning = seeded && !added;
    if added || cleaning {
        crate::commands::library::spawn_scan(app.clone());
    }
    Ok(MusicAccess { granted: true, added, cleaning })
}

#[derive(Serialize)]
pub struct DirEntry {
    pub name: String,
    pub path: String,
}

#[derive(Serialize)]
pub struct DirListing {
    pub path: String,
    /// `None` at the top of shared storage
    pub parent: Option<String>,
    pub dirs: Vec<DirEntry>,
}

/// Lists the folders inside `path` (default: the top of shared storage), for picking music
/// folders. Only folders inside shared storage can be listed.
#[tauri::command(async)]
pub fn android_list_dirs(path: Option<String>) -> Result<DirListing, String> {
    let path = path.map(|p| p.trim_end_matches('/').to_string()).filter(|p| !p.is_empty()).unwrap_or_else(|| MUSIC_ROOT.to_string());
    let inside = path == MUSIC_ROOT || path.starts_with(&format!("{MUSIC_ROOT}/"));
    if !inside || path.split('/').any(|c| c == "..") {
        return Err("m.folders.outside".into());
    }
    let top = path == MUSIC_ROOT;
    let rd = std::fs::read_dir(&path).map_err(|_| "m.folders.unreadable".to_string())?;
    let mut dirs: Vec<DirEntry> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| e.file_name().into_string().ok())
        // hidden folders and app data are never scanned anyway
        .filter(|n| !n.starts_with('.') && !(top && n == "Android"))
        .map(|name| DirEntry { path: format!("{path}/{name}"), name })
        .collect();
    dirs.sort_by_key(|d| d.name.to_lowercase());
    let parent = if top { None } else { path.rsplit_once('/').map(|(p, _)| p.to_string()) };
    Ok(DirListing { path, parent, dirs })
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Insets {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

/// How much of the screen the status bar, gesture bar and camera cutout cover (CSS pixels).
#[tauri::command(async)]
pub fn android_insets(app: AppHandle) -> Result<Insets, String> {
    let native = app.state::<Native<tauri::Wry>>();
    native.0.run_mobile_plugin("insets", ()).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct SleepArgs {
    ms: u64,
}

/// Pauses playback after `ms` milliseconds (0 cancels). The timer runs in Android, not in the page.
#[tauri::command(async)]
pub fn android_sleep_timer(app: AppHandle, ms: u64) -> Result<(), String> {
    let native = app.state::<Native<tauri::Wry>>();
    native.0.run_mobile_plugin::<()>("sleepTimer", SleepArgs { ms }).map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct BarsArgs {
    light: bool,
}

/// Dark status bar icons over a light page (`light`), light icons over a dark one.
#[tauri::command(async)]
pub fn android_system_bars(app: AppHandle, light: bool) -> Result<(), String> {
    let native = app.state::<Native<tauri::Wry>>();
    native.0.run_mobile_plugin::<()>("systemBars", BarsArgs { light }).map_err(|e| e.to_string())
}
