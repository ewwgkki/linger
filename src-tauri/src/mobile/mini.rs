//! Android/iOS stand-in for the desktop mini player window: a phone app has one full-screen window.
use tauri::{State, WebviewWindow};

use crate::state::AppState;

#[tauri::command]
pub fn window_mini(_on: bool, _window: WebviewWindow, _state: State<'_, AppState>) -> Result<(), String> {
    Err("The mini player is not available on this device.".into())
}
