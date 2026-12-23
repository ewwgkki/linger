//! Interface updates without a new installer or APK.
//!
//! The interface (everything in `ui/`) is built into the app. A small signed package can replace
//! it: Linger downloads it in the background and uses it the next time it opens. Playback lives in
//! Rust, so swapping the interface never stops the music.
//!
//! What keeps this safe:
//! - A package is signed with the same key as app updates and checked every time it is loaded.
//! - It names the exact app version it was made for; another version ignores it. The publishing
//!   workflow refuses to make one when anything in `src-tauri/` changed since that version.
//! - A new interface is on trial until it reports that it started (`ui_ready`). If it does not
//!   within `READY_SECS`, the last good interface comes back at once; after `MAX_TRIES` failed
//!   starts that package is never used again. The built-in interface is always the last resort.
//!
//! Packages are published to the GitHub release `ui-v<app version>` as `ui-<rev>.zip`, with
//! `ui.json` naming the newest one. `rev` counts up from 1 for each app version.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::utils::assets::{AssetKey, AssetsIter, CspHash};
use tauri::{App, AppHandle, Assets, Context, Emitter, Manager, Wry};

const MAIN: &str = "main";
const RELEASES: &str = "https://github.com/ewwgkki/linger/releases/download";
const STATE_FILE: &str = "state.json";
/// Inside the package.
const MANIFEST: &str = "ui-package.json";
const MAX_PACKAGE: u64 = 32 * 1024 * 1024;
const MAX_UNPACKED: u64 = 96 * 1024 * 1024;
/// A new interface has this long to report that it started.
const READY_SECS: u64 = 15;
const MAX_TRIES: u8 = 3;
const FIRST_CHECK: Duration = Duration::from_secs(12);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// A window hidden this long counts as closed: the new interface is ready when it is reopened.
#[cfg(desktop)]
const HIDDEN_FOR: Duration = Duration::from_secs(60);
/// The first page request can arrive just before `setup`; it waits at most this long.
const SETUP_WAIT: Duration = Duration::from_secs(5);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `ui.json`: the newest package for one app version.
#[derive(Debug, Clone, PartialEq, Deserialize)]
struct Latest {
    rev: u32,
    size: u64,
    /// the `.sig` file made by `tauri signer sign`
    signature: String,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    app: String,
    rev: u32,
}

/// One unpacked interface, kept in memory: a few megabytes, and nothing on disk can change under it.
#[derive(Debug)]
struct Bundle {
    rev: u32,
    files: HashMap<String, Vec<u8>>,
}

/// What survives a restart. 0 means "none"; for `good` it means the built-in interface.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    app: String,
    /// newest package that started properly
    good: u32,
    /// downloaded, not proven yet
    trial: u32,
    /// starts of `trial` that have not been confirmed
    tries: u8,
    /// newest package that failed; it and anything older are never fetched again
    bad: u32,
}

impl Saved {
    /// Packages belong to one app version: a new version starts from its built-in interface.
    fn for_app(self, app: &str) -> Saved {
        if self.app == app { self } else { Saved { app: app.into(), ..Saved::default() } }
    }

    /// Gives up on a trial that failed too often, then says which package to use.
    fn choose(&mut self) -> u32 {
        if self.trial > 0 && self.tries >= MAX_TRIES {
            self.bad = self.bad.max(self.trial);
            self.trial = 0;
            self.tries = 0;
        }
        if self.trial > self.good { self.trial } else { self.good }
    }

    /// The package cannot be read any more: forget it, so it is downloaded again.
    fn lost(&mut self, rev: u32) {
        if self.trial == rev {
            self.trial = 0;
            self.tries = 0;
        }
        if self.good == rev {
            self.good = 0;
        }
    }

    fn wants(&self, rev: u32) -> bool {
        rev > self.good.max(self.trial).max(self.bad)
    }

    fn downloaded(&mut self, rev: u32) {
        self.trial = rev;
        self.tries = 0;
    }

    fn started(&mut self, rev: u32) {
        if rev == self.trial {
            self.tries = self.tries.saturating_add(1);
        }
    }

    fn confirm(&mut self, rev: u32) {
        self.good = self.good.max(rev);
        if self.trial <= self.good {
            self.trial = 0;
            self.tries = 0;
        }
    }

    fn keeps(&self, rev: u32) -> bool {
        rev > 0 && (rev == self.good || rev == self.trial)
    }
}

/// Checks the signature (both arguments base64, as Tauri writes them).
fn verify(data: &[u8], signature: &str, pubkey: &str) -> Result<(), String> {
    use base64::Engine;
    let text = |s: &str| -> Result<String, String> {
        let raw = base64::engine::general_purpose::STANDARD.decode(s.trim()).map_err(|e| e.to_string())?;
        String::from_utf8(raw).map_err(|e| e.to_string())
    };
    let key = minisign_verify::PublicKey::decode(&text(pubkey)?).map_err(|e| e.to_string())?;
    let sig = minisign_verify::Signature::decode(&text(signature)?).map_err(|e| e.to_string())?;
    key.verify(data, &sig, false).map_err(|e| e.to_string())
}

/// Reads a package whose signature has been checked. It must be for this app version and `rev`.
fn unpack(data: &[u8], app: &str, rev: u32) -> Result<Bundle, String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).map_err(|e| e.to_string())?;
    let mut files = HashMap::new();
    let mut left = MAX_UNPACKED;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().to_string();
        let mut body = Vec::new();
        (&mut f).take(left + 1).read_to_end(&mut body).map_err(|e| e.to_string())?;
        left = left.checked_sub(body.len() as u64).ok_or("the package is too large")?;
        files.insert(name, body);
    }
    let manifest: Manifest =
        serde_json::from_slice(files.get(MANIFEST).ok_or("no manifest")?).map_err(|e| e.to_string())?;
    if manifest.app != app || manifest.rev != rev {
        return Err(format!("made for {} rev {}, not {app} rev {rev}", manifest.app, manifest.rev));
    }
    for page in ["index.html", "mobile.html"] {
        if !files.contains_key(page) {
            return Err(format!("no {page}"));
        }
    }
    Ok(Bundle { rev, files })
}

fn package_path(dir: &Path, rev: u32) -> PathBuf {
    dir.join(format!("ui-{rev}.zip"))
}

fn sig_path(dir: &Path, rev: u32) -> PathBuf {
    dir.join(format!("ui-{rev}.zip.sig"))
}

fn load(dir: &Path, rev: u32, app: &str, pubkey: &str) -> Result<Bundle, String> {
    let data = std::fs::read(package_path(dir, rev)).map_err(|e| e.to_string())?;
    let sig = std::fs::read_to_string(sig_path(dir, rev)).map_err(|e| e.to_string())?;
    verify(&data, &sig, pubkey)?;
    unpack(&data, app, rev)
}

/// Written next to the target and renamed, so a crash never leaves half a file.
fn write_whole(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

fn read_saved(dir: &Path, app: &str) -> Saved {
    let saved: Saved =
        std::fs::read(dir.join(STATE_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    saved.for_app(app)
}

fn write_saved(dir: &Path, saved: &Saved) {
    let done = std::fs::create_dir_all(dir)
        .and_then(|()| write_whole(&dir.join(STATE_FILE), &serde_json::to_vec(saved).unwrap_or_default()));
    if let Err(e) = done {
        eprintln!("linger: interface update state: {e}");
    }
}

/// Removes packages no longer needed. Only files this module names itself are touched.
fn sweep(dir: &Path, saved: &Saved) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let rev = name
            .strip_prefix("ui-")
            .and_then(|n| n.split('.').next())
            .and_then(|n| n.parse::<u32>().ok());
        if rev.is_some_and(|r| !saved.keeps(r)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The best usable interface: the chosen package, else the one before it, else the built-in one.
fn pick(dir: &Path, saved: &mut Saved, pubkey: &str) -> Option<Arc<Bundle>> {
    loop {
        let rev = saved.choose();
        if rev == 0 {
            return None;
        }
        match load(dir, rev, &saved.app, pubkey) {
            Ok(b) => return Some(Arc::new(b)),
            Err(e) => {
                eprintln!("linger: interface package {rev}: {e}");
                saved.lost(rev);
            }
        }
    }
}

#[derive(Default)]
struct Inner {
    /// `setup` has chosen, or the first request gave up waiting for it
    chosen: bool,
    saved: Saved,
    /// `None`: the built-in interface
    current: Option<Arc<Bundle>>,
    /// the current package's page has been requested
    opened: bool,
    /// a package failed since this launch: no more swaps until the next one
    failed: bool,
}

struct Env {
    app: AppHandle,
    dir: PathBuf,
    pubkey: String,
    base: String,
}

#[derive(Default)]
pub struct Ota {
    env: OnceLock<Env>,
    inner: Mutex<Inner>,
    ready: Condvar,
    /// one check or download at a time
    fetching: Mutex<()>,
}

/// Serves the interface to the webview: the current package, or what is built in.
struct Served {
    builtin: Box<dyn Assets<Wry>>,
    ota: Arc<Ota>,
}

impl Served {
    fn current(&self) -> Option<Arc<Bundle>> {
        let mut inner = lock(&self.ota.inner);
        if !inner.chosen {
            inner = self
                .ota
                .ready
                .wait_timeout_while(inner, SETUP_WAIT, |i| !i.chosen)
                .unwrap_or_else(|e| e.into_inner())
                .0;
            inner.chosen = true;
        }
        inner.current.clone()
    }
}

impl Assets<Wry> for Served {
    fn setup(&self, app: &App<Wry>) {
        self.builtin.setup(app);
        if let Err(e) = self.ota.setup(app) {
            eprintln!("linger: interface updates are off: {e}");
        }
        let mut inner = lock(&self.ota.inner);
        inner.chosen = true;
        self.ota.ready.notify_all();
    }

    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        let Some(bundle) = self.current() else { return self.builtin.get(key) };
        let name = key.as_ref().trim_start_matches('/');
        let body = bundle.files.get(name)?.clone();
        if name.ends_with(".html") {
            self.ota.opened(&bundle);
        }
        Some(Cow::Owned(body))
    }

    fn iter(&self) -> Box<AssetsIter<'_>> {
        self.builtin.iter()
    }

    /// Hashes are for inline scripts, which the interface does not have (ui/test checks this).
    fn csp_hashes(&self, html_path: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        if self.current().is_some() { Box::new(std::iter::empty()) } else { self.builtin.csp_hashes(html_path) }
    }
}

struct Nothing;

impl Assets<Wry> for Nothing {
    fn get(&self, _: &AssetKey) -> Option<Cow<'_, [u8]>> {
        None
    }
    fn iter(&self) -> Box<AssetsIter<'_>> {
        Box::new(std::iter::empty())
    }
    fn csp_hashes(&self, _: &AssetKey) -> Box<dyn Iterator<Item = CspHash<'_>> + '_> {
        Box::new(std::iter::empty())
    }
}

/// Puts the update-aware asset source in front of the built-in one. Call before `build`.
pub fn install(context: &mut Context<Wry>) {
    let builtin = context.set_assets(Box::new(Nothing));
    context.set_assets(Box::new(Served { builtin, ota: Arc::default() }));
}

impl Ota {
    fn setup(self: &Arc<Self>, app: &App<Wry>) -> Result<(), String> {
        app.manage(self.clone());
        let dir = crate::data_dir(app.handle()).map_err(|e| e.to_string())?.join("ui");
        let version = app.package_info().version.to_string();
        let pubkey = app
            .config()
            .plugins
            .0
            .get("updater")
            .and_then(|u| u.get("pubkey"))
            .and_then(|k| k.as_str())
            .ok_or("no update key")?
            .to_string();
        let base = format!("{RELEASES}/ui-v{version}");
        // debug builds can be tested against a local server with its own key
        #[cfg(debug_assertions)]
        let (base, pubkey) =
            (std::env::var("LINGER_UI_URL").unwrap_or(base), std::env::var("LINGER_UI_PUBKEY").unwrap_or(pubkey));

        let before = read_saved(&dir, &version);
        let mut saved = before.clone();
        let current = pick(&dir, &mut saved, &pubkey);
        if saved != before {
            write_saved(&dir, &saved);
        }
        sweep(&dir, &saved);
        {
            let mut inner = lock(&self.inner);
            // too late when the page already started with the built-in interface
            if !inner.chosen {
                inner.current = current;
            }
            inner.saved = saved;
        }
        let _ = self.env.set(Env { app: app.handle().clone(), dir, pubkey, base });
        Ok(())
    }

    /// The page of `bundle` was requested. An unproven one gets a deadline to report that it runs.
    fn opened(self: &Arc<Self>, bundle: &Arc<Bundle>) {
        let Some(env) = self.env.get() else { return };
        {
            let mut inner = lock(&self.inner);
            let is_current = inner.current.as_ref().is_some_and(|c| Arc::ptr_eq(c, bundle));
            if !is_current || inner.opened {
                return;
            }
            inner.opened = true;
            if inner.saved.good >= bundle.rev {
                return;
            }
            // counted before it runs, so an interface that takes the whole app down is counted too
            inner.saved.started(bundle.rev);
            write_saved(&env.dir, &inner.saved);
        }
        let (ota, rev) = (self.clone(), bundle.rev);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(READY_SECS));
            ota.expire(rev);
        });
    }

    /// The deadline for `rev` passed: if it never reported in, go back to the last good interface.
    fn expire(&self, rev: u32) {
        let Some(env) = self.env.get() else { return };
        {
            let mut inner = lock(&self.inner);
            let running = inner.current.as_ref().is_some_and(|c| c.rev == rev);
            if !running || inner.saved.good >= rev {
                return;
            }
            eprintln!("linger: interface package {rev} did not start; going back");
            inner.failed = true;
            let good = inner.saved.good;
            inner.current = (good > 0)
                .then(|| load(&env.dir, good, &inner.saved.app, &env.pubkey).ok())
                .flatten()
                .map(Arc::new);
            inner.opened = false;
        }
        reload(&env.app);
    }

    fn confirm(&self) {
        let Some(env) = self.env.get() else { return };
        let mut inner = lock(&self.inner);
        let Some(rev) = inner.current.as_ref().map(|c| c.rev) else { return };
        if !inner.opened || inner.saved.good >= rev {
            return;
        }
        inner.saved.confirm(rev);
        write_saved(&env.dir, &inner.saved);
        sweep(&env.dir, &inner.saved);
    }

    /// Fetches the newest package for this app version if there is one. `true` when one is new.
    fn check(&self) -> Result<bool, String> {
        let Some(env) = self.env.get() else { return Ok(false) };
        let _one = lock(&self.fetching);
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(8))
            .timeout_read(Duration::from_secs(30))
            .user_agent(concat!("Linger/", env!("CARGO_PKG_VERSION")))
            .build();
        let latest: Latest = match agent.get(&format!("{}/ui.json", env.base)).call() {
            Ok(r) => serde_json::from_reader(r.into_reader().take(64 * 1024)).map_err(|e| e.to_string())?,
            // nothing published for this version
            Err(ureq::Error::Status(404, _)) => return Ok(false),
            Err(e) => return Err(e.to_string()),
        };
        let app = {
            let inner = lock(&self.inner);
            if !inner.saved.wants(latest.rev) {
                return Ok(false);
            }
            inner.saved.app.clone()
        };
        if latest.size == 0 || latest.size > MAX_PACKAGE {
            return Err("unexpected package size".into());
        }
        let mut data = Vec::with_capacity(latest.size as usize);
        agent
            .get(&format!("{}/ui-{}.zip", env.base, latest.rev))
            .call()
            .map_err(|e| e.to_string())?
            .into_reader()
            .take(latest.size + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() as u64 != latest.size {
            return Err("the download is incomplete".into());
        }
        verify(&data, &latest.signature, &env.pubkey)?;
        unpack(&data, &app, latest.rev)?;

        std::fs::create_dir_all(&env.dir).map_err(|e| e.to_string())?;
        write_whole(&sig_path(&env.dir, latest.rev), latest.signature.as_bytes()).map_err(|e| e.to_string())?;
        write_whole(&package_path(&env.dir, latest.rev), &data).map_err(|e| e.to_string())?;
        let mut inner = lock(&self.inner);
        inner.saved.downloaded(latest.rev);
        write_saved(&env.dir, &inner.saved);
        sweep(&env.dir, &inner.saved);
        drop(inner);
        let _ = env.app.emit("ui-update://ready", ());
        Ok(true)
    }

    /// Switches to a downloaded package now. The page reloads; playback goes on.
    fn apply(&self) -> bool {
        let Some(env) = self.env.get() else { return false };
        {
            let mut inner = lock(&self.inner);
            if inner.pending().is_none() {
                return false;
            }
            let mut saved = inner.saved.clone();
            let next = pick(&env.dir, &mut saved, &env.pubkey);
            if saved != inner.saved {
                write_saved(&env.dir, &saved);
                inner.saved = saved;
            }
            let running = inner.current.as_ref().map_or(0, |c| c.rev);
            if next.as_ref().map_or(0, |b| b.rev) <= running {
                return false;
            }
            inner.current = next;
            inner.opened = false;
        }
        reload(&env.app);
        true
    }
}

impl Inner {
    /// A downloaded package that is not on screen yet.
    fn pending(&self) -> Option<u32> {
        let running = self.current.as_ref().map_or(0, |c| c.rev);
        (!self.failed && self.saved.trial > running).then_some(self.saved.trial)
    }
}

fn reload(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        if let Err(e) = w.reload() {
            eprintln!("linger: interface reload: {e}");
        }
    }
}

/// Starts the background checks; call after `AppState` is managed.
pub fn init(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            if crate::update::interface_updates(&app, false) {
                if let Some(ota) = app.try_state::<Arc<Ota>>() {
                    match ota.check() {
                        #[cfg(desktop)]
                        Ok(true) => apply_if_hidden(&app),
                        Ok(_) => {}
                        Err(e) => eprintln!("linger: interface update: {e}"),
                    }
                }
            }
            std::thread::sleep(CHECK_EVERY);
        }
    });
}

/// The window was closed to the tray, where Linger can stay for weeks: if it is still hidden in a
/// minute, load a waiting interface so the window opens with it.
#[cfg(desktop)]
pub fn on_hidden(app: &AppHandle) {
    let waiting = app.try_state::<Arc<Ota>>().is_some_and(|o| lock(&o.inner).pending().is_some());
    if !waiting {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(HIDDEN_FOR);
        apply_if_hidden(&app);
    });
}

#[cfg(desktop)]
fn apply_if_hidden(app: &AppHandle) {
    let Some(w) = app.get_webview_window(MAIN) else { return };
    // the mini player is a layout of the page: a reload would leave a full page in a tiny window
    let mini = w.is_always_on_top().unwrap_or(true);
    if w.is_visible().unwrap_or(true) || mini {
        return;
    }
    if let Some(ota) = app.try_state::<Arc<Ota>>() {
        ota.apply();
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UiState {
    /// interface update on screen; 0 is the built-in interface
    pub rev: u32,
    /// one is downloaded and waiting for the next start
    pub pending: bool,
}

/// The interface started: it can be trusted from now on.
#[tauri::command(async)]
pub fn ui_ready(app: AppHandle) {
    if let Some(ota) = app.try_state::<Arc<Ota>>() {
        ota.confirm();
    }
}

/// `check`: look for a newer interface first (the "Check for updates" button).
#[tauri::command(async)]
pub fn ui_state(check: bool, app: AppHandle) -> UiState {
    let Some(ota) = app.try_state::<Arc<Ota>>() else { return UiState { rev: 0, pending: false } };
    if check && crate::update::interface_updates(&app, true) {
        if let Err(e) = ota.check() {
            eprintln!("linger: interface update: {e}");
        }
    }
    let inner = lock(&ota.inner);
    UiState { rev: inner.current.as_ref().map_or(0, |c| c.rev), pending: inner.pending().is_some() }
}

/// Shows the waiting interface now instead of at the next start.
#[tauri::command(async)]
pub fn ui_apply(app: AppHandle) -> bool {
    app.try_state::<Arc<Ota>>().is_some_and(|o| o.apply())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    // a throwaway key pair made for these tests; the signature is of the bytes in SIGNED
    const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEY3RUUzMzUyREJBOUVGRUIKUldUcjc2bmJValB1OSsrb2lIdEd6NEhJZHFkQWM5YnRFWmlqOXRvdmtRa0tTcmFjbGtZZm52U2cK";
    const SIG: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUcjc2bmJValB1OTRhaGpDSnlFN2ZhZFFwTXlWa1Ryb0tKTkcxaG5sYytrK2RLdWF4b3F5cEI4WUtZbU5XRXp3Yzl4cTRFdzdlbzE1SjhLMUprNTlhVmxYMmYvQ01GTUE4PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4MDM5MzQ0CWZpbGU6cy50eHQKSVJWRk4zRTUxalVQQkh2UktSRUViYU9wOUxtRldUM09xMko5WVVmRHVvZ1JOYS9EMHJQb2RzN0MrQmVndnZpUEYyZzlxWFBZcFE5eURGeUowdTU5Q0E9PQo=";
    const SIGNED: &[u8] = b"linger interface test\n";

    fn package(app: &str, rev: u32, pages: &[&str]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file(MANIFEST, opts).unwrap();
        z.write_all(format!(r#"{{"app":"{app}","rev":{rev}}}"#).as_bytes()).unwrap();
        for p in pages {
            z.start_file(*p, opts).unwrap();
            z.write_all(p.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn only_untouched_signed_data_passes() {
        assert_eq!(verify(SIGNED, SIG, KEY), Ok(()));
        assert!(verify(b"linger interface tesT\n", SIG, KEY).is_err());
        assert!(verify(SIGNED, "", KEY).is_err());
        assert!(verify(SIGNED, "bm90IGEgc2lnbmF0dXJl", KEY).is_err());
        // the app's real key did not sign this
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert!(verify(SIGNED, SIG, conf["plugins"]["updater"]["pubkey"].as_str().unwrap()).is_err());
    }

    #[test]
    fn packages_must_match_the_app_and_be_complete() {
        let pages = ["index.html", "mobile.html", "js/app.js"];
        let b = unpack(&package("1.2.3", 4, &pages), "1.2.3", 4).unwrap();
        assert_eq!(b.files["js/app.js"], b"js/app.js");
        assert!(unpack(&package("1.2.4", 4, &pages), "1.2.3", 4).is_err());
        assert!(unpack(&package("1.2.3", 3, &pages), "1.2.3", 4).is_err());
        assert!(unpack(&package("1.2.3", 4, &["index.html"]), "1.2.3", 4).is_err());
        assert!(unpack(b"<html>not found</html>", "1.2.3", 4).is_err());
    }

    #[test]
    fn a_new_interface_is_kept_once_it_starts() {
        let mut s = Saved::default().for_app("1.0.0");
        assert_eq!(s.choose(), 0);
        assert!(s.wants(1));
        s.downloaded(1);
        assert!(!s.wants(1));
        assert_eq!(s.choose(), 1);
        s.started(1);
        s.confirm(1);
        assert_eq!((s.good, s.trial, s.tries), (1, 0, 0));
        assert_eq!(s.choose(), 1);
        assert!(!s.wants(1));
        assert!(s.wants(2));
    }

    #[test]
    fn a_broken_interface_is_dropped_for_the_last_good_one() {
        let mut s = Saved { app: "1.0.0".into(), good: 1, ..Saved::default() };
        s.downloaded(2);
        for _ in 0..MAX_TRIES {
            assert_eq!(s.choose(), 2);
            s.started(2);
        }
        assert_eq!(s.choose(), 1);
        assert_eq!((s.good, s.trial, s.bad), (1, 0, 2));
        assert!(!s.wants(2), "a failed package is not fetched again");
        assert!(s.wants(3), "its replacement is");
    }

    #[test]
    fn a_download_during_a_trial_replaces_it() {
        let mut s = Saved { app: "1.0.0".into(), trial: 2, tries: 1, ..Saved::default() };
        s.downloaded(3);
        s.confirm(2);
        assert_eq!((s.good, s.trial, s.tries), (2, 3, 0));
        assert!(s.keeps(2) && s.keeps(3) && !s.keeps(1) && !s.keeps(0));
    }

    #[test]
    fn a_new_app_version_starts_clean() {
        let s = Saved { app: "1.0.0".into(), good: 5, trial: 6, tries: 1, bad: 4 };
        assert_eq!(s.clone().for_app("1.0.0"), s);
        assert_eq!(s.for_app("1.0.1"), Saved { app: "1.0.1".into(), ..Saved::default() });
    }

    #[test]
    fn unreadable_packages_fall_back_and_are_swept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(package_path(dir.path(), 2), b"junk").unwrap();
        std::fs::write(sig_path(dir.path(), 2), SIG).unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"mine").unwrap();
        let mut s = Saved { app: "1.0.0".into(), good: 1, trial: 2, ..Saved::default() };
        assert!(pick(dir.path(), &mut s, KEY).is_none());
        assert_eq!((s.good, s.trial, s.bad), (0, 0, 0));
        write_saved(dir.path(), &s);
        sweep(dir.path(), &s);
        assert!(!package_path(dir.path(), 2).exists() && !sig_path(dir.path(), 2).exists());
        assert!(dir.path().join("notes.txt").exists());
        assert_eq!(read_saved(dir.path(), "1.0.0"), s);
    }
}
