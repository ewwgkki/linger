//! "Start when I sign in": the system's own list of login items is the only record of this setting,
//! so turning it off in Task Manager or removing it by hand shows in Settings too.
//!
//! Windows: a value in the user's `Run` registry key (the uninstaller removes the value named after
//! the app). macOS: a launch agent. A start from there is quiet: no window, only the tray icon.

use tauri::{AppHandle, Context, Manager, Wry};

use crate::state::AppState;

/// Tells a start at sign-in from one by the user.
const ARG: &str = "--autostart";
/// An update restarts Linger with the arguments it was started with; the user is watching then,
/// so that start must not be quiet.
const SHOW_KEY: &str = "show_next_start";

fn quiet() -> bool {
    std::env::args().skip(1).any(|a| a == ARG)
}

/// Keeps the main window closed on a start at sign-in; call before the app is built.
pub fn prepare(context: &mut Context<Wry>) {
    if quiet() {
        for w in &mut context.config_mut().app.windows {
            w.visible = false;
            w.focus = false;
        }
    }
}

/// Call after the tray icon was set up. Without one (`tray` is false) a hidden window could not be reached.
pub fn init(app: &AppHandle, tray: bool) {
    let updated = {
        let state = app.state::<AppState>();
        let db = state.db();
        let on = db.setting(SHOW_KEY).ok().flatten().as_deref() == Some("true");
        if on {
            let _ = db.set_setting(SHOW_KEY, "false");
        }
        on
    };
    if quiet() && (updated || !tray) {
        crate::tray::show(app);
    }
    // the app may have been moved since; a debug build must not take over the installed one's entry
    #[cfg(not(debug_assertions))]
    std::thread::spawn(|| {
        if os::enabled() {
            if let Err(e) = os::write() {
                eprintln!("linger: start at sign-in: {e}");
            }
        }
    });
}

/// An update is about to restart the app (`true`), or did not after all (`false`).
pub fn show_next_start(app: &AppHandle, on: bool) {
    let _ = app.state::<AppState>().db().set_setting(SHOW_KEY, if on { "true" } else { "false" });
}

#[tauri::command(async)]
pub fn autostart_get() -> bool {
    os::enabled()
}

#[tauri::command(async)]
pub fn autostart_set(enabled: bool) -> Result<(), String> {
    if enabled { os::enable() } else { os::disable() }
}

/// The command line for the `Run` key; quoted, because user names can contain spaces.
#[cfg(any(windows, test))]
fn run_command(exe: &str) -> String {
    format!("\"{exe}\" {ARG}")
}

/// Task Manager keeps its own switch next to the `Run` key: an odd first byte means turned off.
#[cfg(any(windows, test))]
fn approved(value: Option<&[u8]>) -> bool {
    value.and_then(|v| v.first()).is_none_or(|b| b % 2 == 0)
}

#[cfg(any(target_os = "macos", test))]
fn launch_agent(label: &str, exe: &str) -> String {
    let exe = exe.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    // AbandonProcessGroup: otherwise launchd ends the restarted app when an update replaces this one
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>AssociatedBundleIdentifiers</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{exe}</string>
    <string>{ARG}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>AbandonProcessGroup</key>
  <true/>
  <key>LimitLoadToSessionType</key>
  <string>Aqua</string>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    )
}

#[cfg(windows)]
mod os {
    use windows_registry::CURRENT_USER;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    /// The product name: Tauri's uninstaller removes the value with this name.
    const NAME: &str = "Linger";

    pub fn enabled() -> bool {
        let listed = CURRENT_USER.open(RUN).and_then(|k| k.get_string(NAME)).is_ok();
        let switch = CURRENT_USER.open(APPROVED).and_then(|k| k.get_value(NAME)).ok();
        listed && super::approved(switch.as_deref())
    }

    pub fn write() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        CURRENT_USER
            .create(RUN)
            .and_then(|k| k.set_string(NAME, super::run_command(&exe.to_string_lossy())))
            .map_err(|e| e.to_string())
    }

    pub fn enable() -> Result<(), String> {
        write()?;
        forget_switch();
        if enabled() { Ok(()) } else { Err("still turned off in Task Manager".into()) }
    }

    pub fn disable() -> Result<(), String> {
        let key = CURRENT_USER.create(RUN).map_err(|e| e.to_string())?;
        if key.get_value(NAME).is_ok() {
            key.remove_value(NAME).map_err(|e| e.to_string())?;
        }
        forget_switch();
        Ok(())
    }

    fn forget_switch() {
        if let Ok(k) = CURRENT_USER.options().read().write().open(APPROVED) {
            let _ = k.remove_value(NAME);
        }
    }
}

#[cfg(target_os = "macos")]
mod os {
    use std::path::PathBuf;

    const LABEL: &str = "io.github.ewwgkki.linger";

    fn file() -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        Some(PathBuf::from(home).join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
    }

    pub fn enabled() -> bool {
        file().is_some_and(|f| f.exists())
    }

    /// Takes effect at the next sign-in; loading it now would start a second Linger.
    pub fn write() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let file = file().ok_or("no home folder")?;
        let text = super::launch_agent(LABEL, &exe.to_string_lossy());
        // an unchanged file stays untouched: macOS announces every new login item
        if std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
            return Ok(());
        }
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&file, text).map_err(|e| e.to_string())
    }

    pub fn enable() -> Result<(), String> {
        write()
    }

    pub fn disable() -> Result<(), String> {
        match file().map(std::fs::remove_file) {
            Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }
}

/// Linux is only used for development.
#[cfg(not(any(windows, target_os = "macos")))]
mod os {
    pub fn enabled() -> bool {
        false
    }
    #[cfg(not(debug_assertions))]
    pub fn write() -> Result<(), String> {
        Ok(())
    }
    pub fn enable() -> Result<(), String> {
        Err("not supported on this system".into())
    }
    pub fn disable() -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_with_spaces_stays_one_argument() {
        assert_eq!(
            run_command(r"C:\Users\Kai W\AppData\Local\Linger\linger.exe"),
            r#""C:\Users\Kai W\AppData\Local\Linger\linger.exe" --autostart"#
        );
    }

    #[test]
    fn task_manager_can_turn_it_off() {
        assert!(approved(None));
        assert!(approved(Some(&[2, 0, 0, 0])));
        assert!(approved(Some(&[6, 0, 0, 0])));
        assert!(!approved(Some(&[3, 0, 0, 0, 1, 2, 3, 4])));
    }

    #[test]
    fn launch_agent_escapes_the_path() {
        let p = launch_agent("io.github.x", "/Applications/A & B.app/Contents/MacOS/linger");
        assert!(p.contains("<string>/Applications/A &amp; B.app/Contents/MacOS/linger</string>"));
        assert!(p.contains("<string>--autostart</string>"));
    }
}
