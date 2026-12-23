//! Phone updates: the Tauri updater only works on desktop, so Android checks GitHub for the
//! newest `android-v*` release, downloads its APK into the app's cache and hands it to the
//! system installer. Android asks the user to confirm and only accepts an APK signed with the
//! same key as the installed app. Same command names as the desktop `update.rs`.
//!
//! The Google Play build (compiled with `LINGER_STORE=play`) is updated by the store, which
//! forbids apps updating themselves: there every command here does nothing and the settings
//! row is hidden.
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::apkupdate::{self, Found};
use crate::state::AppState;

const AUTO_KEY: &str = "update_auto";
const LAST_KEY: &str = "update_last_check";
const KNOWN_KEY: &str = "update_known_version";
const DAY_SECS: i64 = 24 * 60 * 60;
const CHECK_FAILED: &str = "update.checkFailed";
const INSTALL_FAILED: &str = "update.installFailed";
const NOT_READY: &str = "update.notReady";
/// Android needs "install unknown apps" for Linger; the settings page has been opened.
const ALLOW_INSTALL: &str = "m.update.allowInstall";

/// Built for an app store that does the updating (`LINGER_STORE=play` at compile time).
pub const STORE_BUILD: bool = store_build(option_env!("LINGER_STORE"));

const fn store_build(store: Option<&str>) -> bool {
    match store {
        Some(s) => !s.is_empty(),
        None => false,
    }
}

#[derive(Default)]
pub struct UpdateState {
    pending: Mutex<Option<Found>>,
    file: Mutex<Option<PathBuf>>,
    running: Mutex<Option<Arc<AtomicBool>>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
    /// download size in bytes
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UpdateSettings {
    pub auto: bool,
    pub version: String,
    /// installed from an app store, which does the updating: no update row, no checks
    pub store: bool,
}

#[derive(Debug, Clone, Serialize)]
struct Progress {
    pct: u8,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(30))
        .user_agent(concat!("Linger/", env!("CARGO_PKG_VERSION"), " (Android)"))
        .build()
}

fn auto_enabled(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let saved = state.db().setting(AUTO_KEY).ok().flatten();
    saved.as_deref() != Some("false")
}

/// Whether interface packages (uiota.rs) may be fetched: never in a store build, always when asked
/// by hand, otherwise only while automatic checks are on.
pub fn interface_updates(app: &AppHandle, manual: bool) -> bool {
    !STORE_BUILD && (manual || auto_enabled(app))
}

#[tauri::command(async)]
pub fn update_settings(app: AppHandle) -> UpdateSettings {
    UpdateSettings {
        auto: !STORE_BUILD && auto_enabled(&app),
        version: app.package_info().version.to_string(),
        store: STORE_BUILD,
    }
}

#[tauri::command(async)]
pub fn update_set_auto(enabled: bool, app: AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let result = state.db().set_setting(AUTO_KEY, if enabled { "true" } else { "false" });
    result.map_err(|e| e.to_string())
}

/// `manual: false` is the quiet check at start-up: at most once a day, unless a newer version is
/// already known.
#[tauri::command(async)]
pub fn update_check(manual: bool, app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    if STORE_BUILD {
        return Ok(None);
    }
    let current = app.package_info().version.to_string();
    if !manual {
        if !auto_enabled(&app) {
            return Ok(None);
        }
        let state = app.state::<AppState>();
        let db = state.db();
        let last: Option<i64> = db.setting(LAST_KEY).ok().flatten().and_then(|v| v.parse().ok());
        let known = db.setting(KNOWN_KEY).ok().flatten().is_some_and(|v| apkupdate::is_newer(&v, &current));
        let due = last.is_none_or(|l| now().saturating_sub(l) >= DAY_SECS || l > now());
        if !known && !due {
            return Ok(None);
        }
    }
    let body = agent()
        .get(apkupdate::RELEASES_URL)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| {
            eprintln!("linger: update check: {e}");
            CHECK_FAILED.to_string()
        })?
        .into_string()
        .map_err(|_| CHECK_FAILED.to_string())?;
    let found = apkupdate::pick(&body, &current).map_err(|e| {
        eprintln!("linger: update check: {e}");
        CHECK_FAILED.to_string()
    })?;
    {
        let state = app.state::<AppState>();
        let db = state.db();
        let _ = db.set_setting(LAST_KEY, &now().to_string());
        let _ = db.set_setting(KNOWN_KEY, found.as_ref().map_or("", |f| f.version.as_str()));
    }
    let st = app.state::<UpdateState>();
    let info = found.as_ref().map(|f| UpdateInfo { version: f.version.clone(), notes: f.notes.clone(), size: f.size });
    let mut pending = lock(&st.pending);
    if pending.as_ref().map(|f| &f.version) != found.as_ref().map(|f| &f.version) {
        *lock(&st.file) = None;
    }
    *pending = found;
    Ok(info)
}

fn update_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("updates");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Downloads `found` to `dest`, reporting whole percents. `Ok(false)` when cancelled.
fn download(app: &AppHandle, found: &Found, dest: &PathBuf, stop: &AtomicBool) -> Result<bool, String> {
    let resp = agent().get(&found.url).call().map_err(|e| e.to_string())?;
    let part = dest.with_extension("part");
    let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut reader = resp.into_reader().take(found.size + 1);
    let mut buf = vec![0u8; 64 * 1024];
    let (mut done, mut shown, mut head) = (0u64, None, Vec::new());
    loop {
        if stop.load(Ordering::Relaxed) {
            drop(out);
            let _ = std::fs::remove_file(&part);
            return Ok(false);
        }
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if head.len() < 4 {
            head.extend_from_slice(&buf[..n.min(4)]);
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
        let pct = ((done.min(found.size) as u128 * 100) / found.size.max(1) as u128) as u8;
        if shown != Some(pct) {
            shown = Some(pct);
            let _ = app.emit("update://progress", Progress { pct });
        }
    }
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    if !apkupdate::looks_like_apk(&head, done, found.size) {
        let _ = std::fs::remove_file(&part);
        return Err(format!("unexpected download: {done} of {} bytes", found.size));
    }
    std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Starts the download. Progress arrives as "update://progress", then "update://ready" or "update://failed".
#[tauri::command]
pub fn update_download(app: AppHandle) -> Result<(), String> {
    if STORE_BUILD {
        return Err(NOT_READY.into());
    }
    let st = app.state::<UpdateState>();
    let found = lock(&st.pending).clone().ok_or(NOT_READY)?;
    if lock(&st.file).as_ref().is_some_and(|f| f.is_file()) {
        let _ = app.emit("update://ready", ());
        return Ok(());
    }
    let stop = {
        let mut running = lock(&st.running);
        if running.is_some() {
            return Ok(());
        }
        let stop = Arc::new(AtomicBool::new(false));
        *running = Some(stop.clone());
        stop
    };
    let h = app.clone();
    std::thread::spawn(move || {
        let result = update_dir(&h).and_then(|dir| {
            // only one APK is kept around
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            let dest = dir.join(format!("Linger-{}.apk", found.version));
            download(&h, &found, &dest, &stop).map(|done| done.then_some(dest))
        });
        let st = h.state::<UpdateState>();
        *lock(&st.running) = None;
        match result {
            Ok(Some(dest)) => {
                *lock(&st.file) = Some(dest);
                let _ = h.emit("update://ready", ());
            }
            Ok(None) => {}
            Err(e) => {
                eprintln!("linger: update download: {e}");
                let _ = h.emit("update://failed", ());
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub fn update_cancel(app: AppHandle) {
    let st = app.state::<UpdateState>();
    let stop = lock(&st.running).clone();
    if let Some(stop) = stop {
        stop.store(true, Ordering::Relaxed);
    }
}

/// Opens Android's installer on the downloaded APK. The user confirms there; Linger closes and
/// reopens as the new version. If Linger may not install apps yet, Android's settings page for
/// that opens instead (unless `ask` is false) and this returns `m.update.allowInstall`.
#[tauri::command(async)]
pub fn update_install(app: AppHandle, ask: Option<bool>) -> Result<(), String> {
    if STORE_BUILD {
        return Err(NOT_READY.into());
    }
    let st = app.state::<UpdateState>();
    let file = lock(&st.file).clone().filter(|f| f.is_file()).ok_or(NOT_READY)?;
    install(&app, &file, ask.unwrap_or(true))
}

#[cfg(target_os = "android")]
fn install(app: &AppHandle, file: &std::path::Path, ask: bool) -> Result<(), String> {
    #[derive(Serialize)]
    struct Args {
        path: String,
        ask: bool,
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Started {
        needs_permission: bool,
    }
    let native = app.state::<crate::android::Native<tauri::Wry>>();
    let started: Started = native
        .0
        .run_mobile_plugin("installApk", Args { path: file.to_string_lossy().into_owned(), ask })
        .map_err(|e| {
            eprintln!("linger: update install: {e}");
            INSTALL_FAILED.to_string()
        })?;
    if started.needs_permission {
        return Err(ALLOW_INSTALL.into());
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
fn install(_app: &AppHandle, _file: &std::path::Path, _ask: bool) -> Result<(), String> {
    Err(INSTALL_FAILED.into())
}

