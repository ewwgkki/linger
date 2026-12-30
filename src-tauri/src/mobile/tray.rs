//! Android/iOS stand-in for the desktop tray and window lifecycle: phones have no tray,
//! no close-to-tray and no second instance. Same names as `tray.rs` so shared code compiles.
use serde::Serialize;
use tauri::{AppHandle, RunEvent, State, Window, WindowEvent};

use crate::state::AppState;

pub fn init(_app: &AppHandle) -> tauri::Result<()> {
    Ok(())
}

pub fn notify(_app: &AppHandle) {}

pub fn set_language(_app: &AppHandle, _lang: &str) {}

pub fn show(_app: &AppHandle) {}

pub fn on_window_event(_window: &Window, _ev: &WindowEvent) {}

pub fn on_run_event(_app: &AppHandle, _ev: RunEvent) {}

#[derive(Debug, Clone, Serialize)]
pub struct WindowSettings {
    pub close_to_tray: bool,
    pub visible: bool,
}

#[tauri::command(async)]
pub fn window_settings(_app: AppHandle) -> WindowSettings {
    WindowSettings { close_to_tray: false, visible: true }
}

#[tauri::command(async)]
pub fn window_set_close_to_tray(_enabled: bool, _app: AppHandle, _state: State<'_, AppState>) -> Result<(), String> {
    Ok(())
}
