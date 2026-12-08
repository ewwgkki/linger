//! Android-only: asks for the music permission and points the library at the phone's shared storage.
use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Manager, Runtime, State};

use crate::state::AppState;

pub mod media;

/// The phone's shared storage ("Internal storage" in the Files app).
pub const MUSIC_ROOT: &str = "/storage/emulated/0";

pub struct Native<R: Runtime>(PluginHandle<R>);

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
}

/// Asks for the music permission (once; Android remembers the answer) and, when granted,
/// adds the shared storage as the library folder the first time.
#[tauri::command(async)]
pub fn android_music_access(app: AppHandle, state: State<'_, AppState>) -> Result<MusicAccess, String> {
    let native = app.state::<Native<tauri::Wry>>();
    let access: Access = native.0.run_mobile_plugin("requestMusicAccess", ()).map_err(|e| e.to_string())?;
    if !access.granted {
        return Ok(MusicAccess { granted: false, added: false });
    }
    let added = {
        let db = state.db();
        let roots = db.roots().map_err(|e| e.to_string())?;
        if roots.is_empty() {
            let root = db.add_root(MUSIC_ROOT).map_err(|e| e.to_string())?;
            let mut online = state.online();
            online.insert(root.id);
            state.set_online(online);
            true
        } else {
            false
        }
    };
    if added {
        crate::commands::library::spawn_scan(app.clone());
    }
    Ok(MusicAccess { granted: true, added })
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
