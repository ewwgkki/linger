//! Windows: the native title bar and the thin window border take the theme's background colour,
//! so no white strip sits above the paper/record/fresh themes (macOS draws the theme under a
//! see-through title bar instead, see tauri.macos.conf.json). Other systems: nothing to do.

/// `0x00BBGGRR`, the colour layout Windows expects.
pub fn colorref([r, g, b]: [u8; 3]) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

/// Colours the title bar: `bg` behind it, `ink` for the title text, `dark` for white caption buttons.
#[tauri::command]
pub fn window_caption(window: tauri::WebviewWindow, bg: [u8; 3], ink: [u8; 3], dark: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ffi::c_void;
        use windows_sys::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
        };
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as _;
        let set = |attr: i32, value: u32| unsafe {
            DwmSetWindowAttribute(hwnd, attr as _, &value as *const u32 as *const c_void, 4)
        };
        // Windows 10 knows only light or dark; Windows 11 also takes exact colours. A call that
        // an older Windows does not know just fails, which leaves the system look in place.
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as u32);
        set(DWMWA_CAPTION_COLOR, colorref(bg));
        set(DWMWA_BORDER_COLOR, colorref(bg));
        set(DWMWA_TEXT_COLOR, colorref(ink));
    }
    #[cfg(not(windows))]
    let _ = (window, bg, ink, dark);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorref_is_bgr() {
        assert_eq!(colorref([0xf3, 0xe9, 0xd9]), 0x00d9e9f3);
        assert_eq!(colorref([0, 0, 0]), 0);
    }
}
