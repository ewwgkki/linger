//! Mini player: the main window shrinks to a small always-on-top bar and back. One window keeps
//! one player state; the interface switches its layout with the `mini` class.

use serde::{Deserialize, Serialize};
use tauri::{LogicalSize, PhysicalPosition, PhysicalSize, State, WebviewWindow};

use crate::state::AppState;

/// Where the full window was, to put it back.
const RESTORE_KEY: &str = "mini_restore";
/// Where the user last put the mini bar.
const MINI_POS_KEY: &str = "mini_pos";
const MINI_W: f64 = 480.0;
const MINI_H: f64 = 116.0;
/// Same as the window's minimum in tauri.conf.json.
const MIN_W: f64 = 860.0;
const MIN_H: f64 = 560.0;

/// A window's outer position and inner size in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    #[serde(default)]
    pub max: bool,
}

pub fn parse_rect(saved: Option<&str>) -> Option<Rect> {
    serde_json::from_str::<Rect>(saved?).ok().filter(|r| r.w > 0 && r.h > 0)
}

fn rect_of(window: &WebviewWindow) -> tauri::Result<Rect> {
    let pos = window.outer_position()?;
    let size = window.inner_size()?;
    Ok(Rect { x: pos.x, y: pos.y, w: size.width, h: size.height, max: window.is_maximized()? })
}

fn save(state: &AppState, key: &str, r: &Rect) {
    if let Ok(json) = serde_json::to_string(r) {
        if let Err(e) = state.db().set_setting(key, &json) {
            eprintln!("linger: cannot save the window place: {e}");
        }
    }
}

fn enter(window: &WebviewWindow, state: &AppState) -> tauri::Result<()> {
    save(state, RESTORE_KEY, &rect_of(window)?);
    if window.is_maximized()? {
        window.unmaximize()?;
    }
    // the full window draws the theme under a see-through title bar; the small bar keeps a plain one
    // (switch first: the switch keeps the frame and resizes what is inside it)
    #[cfg(target_os = "macos")]
    window.set_title_bar_style(tauri::TitleBarStyle::Visible)?;
    window.set_min_size(None::<LogicalSize<f64>>)?;
    window.set_size(LogicalSize::new(MINI_W, MINI_H))?;
    window.set_resizable(false)?;
    window.set_always_on_top(true)?;
    let saved = state.db().setting(MINI_POS_KEY).ok().flatten();
    if let Some(p) = parse_rect(saved.as_deref()) {
        window.set_position(PhysicalPosition::new(p.x, p.y))?;
    }
    Ok(())
}

fn leave(window: &WebviewWindow, state: &AppState) -> tauri::Result<()> {
    save(state, MINI_POS_KEY, &rect_of(window)?);
    window.set_always_on_top(false)?;
    window.set_resizable(true)?;
    window.set_min_size(Some(LogicalSize::new(MIN_W, MIN_H)))?;
    #[cfg(target_os = "macos")]
    window.set_title_bar_style(tauri::TitleBarStyle::Overlay)?;
    let saved = state.db().setting(RESTORE_KEY).ok().flatten();
    match parse_rect(saved.as_deref()) {
        Some(r) => {
            // move first, so the full-size window never appears where the small bar was
            window.set_position(PhysicalPosition::new(r.x, r.y))?;
            window.set_size(PhysicalSize::new(r.w, r.h))?;
            if r.max {
                window.maximize()?;
            }
        }
        None => {
            window.set_size(LogicalSize::new(1200.0, 780.0))?;
            window.center()?;
        }
    }
    Ok(())
}

/// `on`: shrink to the mini bar; otherwise go back to the full window where it was.
#[tauri::command]
pub fn window_mini(on: bool, window: WebviewWindow, state: State<'_, AppState>) -> Result<(), String> {
    let done = if on { enter(&window, &state) } else { leave(&window, &state) };
    done.map_err(|e| {
        eprintln!("linger: mini player: {e}");
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_places_round_trip_and_bad_ones_are_ignored() {
        let r = Rect { x: -1200, y: 40, w: 1600, h: 900, max: true };
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(parse_rect(Some(&json)), Some(r));
        assert_eq!(parse_rect(Some(r#"{"x":1,"y":2,"w":300,"h":100}"#)), Some(Rect { x: 1, y: 2, w: 300, h: 100, max: false }));
        assert_eq!(parse_rect(Some("nonsense")), None);
        assert_eq!(parse_rect(Some(r#"{"x":1,"y":2,"w":0,"h":100}"#)), None);
        assert_eq!(parse_rect(None), None);
    }
}
