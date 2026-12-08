//! Android/iOS stand-in for in-app updates: the Tauri updater only works on desktop.
//! A "new version available" notice for phones comes later.
use serde::Serialize;
use tauri::AppHandle;

#[derive(Default)]
pub struct UpdateState;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UpdateSettings {
    pub auto: bool,
    pub version: String,
}

const UNAVAILABLE: &str = "In-app updates are not available on this device yet.";

#[tauri::command(async)]
pub fn update_settings(app: AppHandle) -> UpdateSettings {
    UpdateSettings { auto: false, version: app.package_info().version.to_string() }
}

#[tauri::command(async)]
pub fn update_set_auto(_enabled: bool, _app: AppHandle) -> Result<(), String> {
    Ok(())
}

#[tauri::command]
pub async fn update_check(_manual: bool, _app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    Ok(None)
}

#[tauri::command]
pub fn update_download(_app: AppHandle) -> Result<(), String> {
    Err(UNAVAILABLE.into())
}

#[tauri::command]
pub fn update_cancel(_app: AppHandle) {}

#[tauri::command]
pub fn update_install(_app: AppHandle) -> Result<(), String> {
    Err(UNAVAILABLE.into())
}
