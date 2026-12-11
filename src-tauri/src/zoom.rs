//! The main window's content grows with the window (like Spotify): past the default window size the
//! whole interface is zoomed a little, so a maximized or full-screen window is not mostly empty space.

use tauri::{AppHandle, Manager, Window, WindowEvent};

const MAIN: &str = "main";
/// At or below this width (logical pixels) everything keeps its normal size.
const BASE_W: f64 = 1280.0;
/// Width where the zoom reaches its largest step.
const FULL_W: f64 = 2560.0;
const MAX_ZOOM: f64 = 1.4;
/// Window height that still fits the normal layout without crowding; caps the zoom on wide, short windows.
const BASE_H: f64 = 720.0;
/// Zoom moves in steps of this size, so dragging a window edge doesn't re-layout on every pixel.
const STEP: f64 = 0.05;

/// The zoom for a window of `w` × `h` logical pixels.
pub fn zoom_for(w: f64, h: f64) -> f64 {
    if !(w > 0.0 && h > 0.0) {
        return 1.0;
    }
    let by_w = 1.0 + (w - BASE_W).max(0.0) / (FULL_W - BASE_W) * (MAX_ZOOM - 1.0);
    let by_h = h / BASE_H;
    let z = by_w.min(by_h).clamp(1.0, MAX_ZOOM);
    ((z / STEP) + 1e-9).floor() * STEP
}

fn apply(app: &AppHandle) {
    let Some(view) = app.get_webview_window(MAIN) else { return };
    let (Ok(size), Ok(scale)) = (view.inner_size(), view.scale_factor()) else { return };
    let logical = size.to_logical::<f64>(scale);
    let z = zoom_for(logical.width, logical.height);
    let Some(state) = app.try_state::<ZoomState>() else { return };
    let mut last = state.0.lock().unwrap_or_else(|e| e.into_inner());
    if (*last - z).abs() < 1e-6 {
        return;
    }
    if let Err(e) = view.set_zoom(z) {
        eprintln!("linger: cannot zoom the window: {e}");
        return;
    }
    *last = z;
}

/// The zoom last applied to the main window.
pub struct ZoomState(std::sync::Mutex<f64>);

impl Default for ZoomState {
    fn default() -> Self {
        Self(std::sync::Mutex::new(1.0))
    }
}

pub fn on_window_event(window: &Window, ev: &WindowEvent) {
    if window.label() != MAIN {
        return;
    }
    if matches!(ev, WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }) {
        apply(window.app_handle());
    }
}

/// Zooms the main window for the size it opens at.
pub fn init(app: &AppHandle) {
    app.manage(ZoomState::default());
    apply(app);
}

#[cfg(test)]
mod tests {
    use super::zoom_for;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn normal_and_small_windows_keep_their_size() {
        assert!(close(zoom_for(1200.0, 780.0), 1.0));
        assert!(close(zoom_for(1280.0, 800.0), 1.0));
        assert!(close(zoom_for(480.0, 116.0), 1.0)); // mini player
        assert!(close(zoom_for(0.0, 0.0), 1.0));
    }

    #[test]
    fn big_windows_grow_in_steps_up_to_a_limit() {
        assert!(close(zoom_for(1920.0, 1040.0), 1.2));
        assert!(close(zoom_for(2560.0, 1400.0), 1.4));
        assert!(close(zoom_for(3840.0, 2100.0), 1.4));
        assert!(close(zoom_for(1600.0, 900.0), 1.1));
    }

    #[test]
    fn short_wide_windows_are_capped_by_height() {
        assert!(close(zoom_for(2560.0, 760.0), 1.05));
        assert!(close(zoom_for(2560.0, 600.0), 1.0));
    }
}
