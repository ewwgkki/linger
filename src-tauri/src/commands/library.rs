//! Library commands and events for the frontend.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::db::{Db, Root, SongRow};
use crate::dups::{self, Group};
use crate::scan::{root_online, scan_shared, Skipped};
use crate::state::AppState;

const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RootDto {
    pub id: i64,
    pub path: String,
    pub online: bool,
    pub count: usize,
}

/// Field names match the web version's library JSON.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SongDto {
    pub id: String,
    pub t: String,
    pub a: String,
    pub b: String,
    pub n: u32,
    /// seconds
    pub s: f64,
    pub c: String,
    pub f: String,
    pub br: u32,
    pub z: u64,
    pub pc: u8,
    pub r: i64,
    pub p: String,
    pub st: u64,
    pub av: bool,
    /// when the file was put in its folder (unix seconds)
    pub ad: i64,
    /// when a cover was picked by hand (pc 4); changes the cover address so the new one shows
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mc: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LibraryDto {
    pub roots: Vec<RootDto>,
    pub songs: Vec<SongDto>,
    /// songs the user hid from the library: left out of `songs`, still playable from playlists
    pub hidden: Vec<SongDto>,
    pub scanned_at: Option<i64>,
    pub ffmpeg: bool,
    /// duplicate songs are shown once (setting, on by default)
    pub merge: bool,
    /// groups of duplicates among the shown songs (merged, or shown apart by the user's choice)
    pub dups: Vec<DupDto>,
    /// the spare copies of merged songs (left out of `songs` and `hidden`)
    pub copies: Vec<SongDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DupDto {
    pub k: String,
    /// the shown copy first, then the spares
    pub ids: Vec<String>,
    /// the shown copy is the user's pick
    pub pick: bool,
    /// shown apart by the user's choice
    pub split: bool,
}

/// Trims trailing separators ("D:\m\" == "D:\m") except on a drive root ("D:\")
/// or a UNC share root ("\\nas\music\"); separators are otherwise kept as given.
pub fn normalize_root(p: &str) -> String {
    let p = p.trim();
    let is_sep = |c: char| c == '\\' || c == '/';
    let t = p.trim_end_matches(is_sep);
    if t.is_empty() {
        // "/" (or "\\") stays as given; blank input becomes ""
        return if p.is_empty() { String::new() } else { p[..1].to_string() };
    }
    let b = t.as_bytes();
    if b.len() == 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        return format!("{t}\\");
    }
    if p.starts_with("\\\\") || p.starts_with("//") {
        let parts = t[2..].split(is_sep).filter(|s| !s.is_empty()).count();
        if parts <= 2 {
            let sep = if p.starts_with("\\\\") { '\\' } else { '/' };
            return format!("{t}{sep}");
        }
    }
    t.to_string()
}

pub fn roots_dto(db: &Db, online: &HashSet<i64>) -> crate::db::Result<Vec<RootDto>> {
    let counts = db.root_song_counts()?;
    Ok(db
        .roots()?
        .into_iter()
        .map(|r| RootDto {
            online: online.contains(&r.id),
            count: counts.get(&r.id).copied().unwrap_or(0),
            id: r.id,
            path: r.path,
        })
        .collect())
}

fn song_dto(s: SongRow, online: &HashSet<i64>) -> SongDto {
    SongDto {
        av: online.contains(&s.root_id),
        ad: s.added.unwrap_or(s.mtime),
        id: s.id,
        t: s.title,
        a: s.artist,
        b: s.album,
        n: s.track,
        s: s.duration,
        c: s.codec,
        f: s.ext,
        br: s.bitrate,
        z: s.size,
        pc: s.cover,
        r: s.root_id,
        p: s.rel,
        st: s.start_ms,
        mc: None,
    }
}

pub fn library_dto(db: &Db, online: &HashSet<i64>, ffmpeg: bool) -> crate::db::Result<LibraryDto> {
    Ok(library_parts(db, online, ffmpeg)?.0)
}

pub fn merge_on(db: &Db) -> crate::db::Result<bool> {
    Ok(db.setting(dups::SETTING)?.as_deref() != Some("0"))
}

/// The library, with the duplicate groups among shown songs and among hidden songs.
pub fn library_parts(db: &Db, online: &HashSet<i64>, ffmpeg: bool) -> crate::db::Result<(LibraryDto, Vec<Group>, Vec<Group>)> {
    // a song without its own cover shows one found online (pc 3) when there is one
    let net = db.net_cover_ok_keys()?;
    let hidden_ids = db.hidden_ids()?;
    // a cover picked by hand (pc 4) wins over the song's own
    let manual = db.manual_covers()?;
    let (mut songs, mut hidden): (Vec<SongDto>, Vec<SongDto>) = db.all_songs()?.into_iter().map(|mut s| {
        let picked = manual.get(&s.id).map(|(_, at)| *at);
        if picked.is_some() {
            s.cover = 4;
        } else if s.cover == 0 && !net.is_empty() && crate::netcover::song_key(&s).is_some_and(|k| net.contains(&k)) {
            s.cover = 3;
        }
        SongDto { mc: picked, ..song_dto(s, online) }
    }).partition(|s| !hidden_ids.contains(&s.id));
    for list in [&mut songs, &mut hidden] {
        list.sort_by(|x, y| (&x.a, &x.b, x.n, &x.t).cmp(&(&y.a, &y.b, y.n, &y.t)));
    }
    let merge = merge_on(db)?;
    let (mut groups, mut hidden_groups, mut copies) = (Vec::new(), Vec::new(), Vec::new());
    if merge {
        let prefs = db.dup_prefs()?;
        groups = dups::find(&songs, &prefs);
        copies = dups::take_spares(&mut songs, &groups);
        hidden_groups = dups::find(&hidden, &HashMap::new());
        copies.extend(dups::take_spares(&mut hidden, &hidden_groups));
    }
    let lib = LibraryDto {
        roots: roots_dto(db, online)?,
        songs,
        hidden,
        scanned_at: db.setting("scanned_at")?.and_then(|v| v.parse().ok()),
        ffmpeg,
        merge,
        dups: groups.iter().map(|g| DupDto { k: g.key.clone(), ids: g.ids.clone(), pick: g.picked, split: g.split }).collect(),
        copies,
    };
    Ok((lib, groups, hidden_groups))
}

/// Moves favorites, playlist items and lyrics from spare copies to the copy that is shown, and
/// from songs that left the library to the one other copy of the same song still in it.
/// Returns how many favorites and items moved.
pub fn adopt_spares(db: &mut Db, lib: &LibraryDto, groups: &[Group]) -> crate::db::Result<usize> {
    if !lib.merge {
        return Ok(0);
    }
    let mut moves: Vec<(String, String)> = groups.iter().filter(|g| !g.split)
        .flat_map(|g| g.ids[1..].iter().map(|x| (x.clone(), g.ids[0].clone()))).collect();
    let orphans = db.orphan_saved()?;
    if !orphans.is_empty() {
        let mut by_key: HashMap<String, Vec<(f64, &str)>> = HashMap::new();
        for s in &lib.songs {
            if let Some(k) = dups::key_of(&s.t, &s.a) {
                by_key.entry(k).or_default().push((s.s, &s.id));
            }
        }
        for (old, t, a, secs) in orphans {
            let Some(k) = dups::key_of(&t, &a) else { continue };
            let mut m = by_key.get(&k).into_iter().flatten().filter(|(d, _)| (d - secs).abs() <= dups::MAX_GAP);
            if let (Some((_, id)), None) = (m.next(), m.next()) {
                moves.push((old, id.to_string()));
            }
        }
    }
    db.adopt_copies(&moves)
}

/// Spare copies not reported after a scan before; remembers them all.
fn newly_merged(db: &Db, lib: &LibraryDto) -> usize {
    let seen: HashSet<String> = db.setting(dups::SEEN).ok().flatten()
        .and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    let now: Vec<&str> = lib.dups.iter().filter(|g| !g.split).flat_map(|g| g.ids[1..].iter().map(String::as_str)).collect();
    let fresh = now.iter().filter(|id| !seen.contains(**id)).count();
    if let Ok(v) = serde_json::to_string(&now) {
        let _ = db.set_setting(dups::SEEN, &v);
    }
    fresh
}

fn changed_saved(app: &AppHandle) {
    let _ = app.emit("playlists://changed", super::playlists::PlaylistsChanged { id: None, favorites: true });
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanFinished {
    /// songs in the whole library
    pub count: usize,
    pub skipped: Vec<Skipped>,
    /// files followed to a new name
    pub renamed: usize,
    /// the folder this pass covered (`None` = all folders)
    pub root: Option<i64>,
    /// spare copies of duplicate songs merged for the first time
    pub merged: usize,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Returns straight from the database; never touches the network. Async: building and
/// serializing a large library must not block the main thread.
#[tauri::command(async)]
pub fn get_library(app: AppHandle, state: State<'_, AppState>) -> Result<LibraryDto, String> {
    let online = state.online();
    let ffmpeg = crate::ffmpeg::find_ffmpeg().is_some();
    let mut db = state.db();
    let (lib, groups, _) = library_parts(&db, &online, ffmpeg).map_err(err)?;
    if adopt_spares(&mut db, &lib, &groups).unwrap_or(0) > 0 {
        changed_saved(&app);
    }
    Ok(lib)
}

/// Shows duplicate songs once (`on`) or every copy on its own.
#[tauri::command(async)]
pub fn set_merge_duplicates(on: bool, state: State<'_, AppState>) -> Result<(), String> {
    state.db().set_setting(dups::SETTING, if on { "1" } else { "0" }).map_err(err)
}

/// Shows this copy for its song instead of the best one.
#[tauri::command(async)]
pub fn dup_keep(song_id: String, state: State<'_, AppState>) -> Result<(), String> {
    let db = state.db();
    let s = db.song(&song_id).map_err(err)?.ok_or_else(|| "not found".to_string())?;
    let key = dups::key_of(&s.title, &s.artist).ok_or_else(|| "not found".to_string())?;
    db.set_dup_keep(&key, Some(&song_id)).map_err(err)
}

/// Shows the copies of one song apart (`split`) or merged again.
#[tauri::command(async)]
pub fn dup_split(key: String, split: bool, state: State<'_, AppState>) -> Result<(), String> {
    state.db().set_dup_split(&key, split).map_err(err)
}

/// Hides songs from the library (`hide`) or shows them again; their files are never touched.
/// Returns how many songs changed.
#[tauri::command(async)]
pub fn set_songs_hidden(song_ids: Vec<String>, hide: bool, app: AppHandle, state: State<'_, AppState>) -> Result<usize, String> {
    let mut db = state.db();
    // a merged song is hidden (and shown again) with all of its copies
    let (_, shown, hidden) = library_parts(&db, &state.online(), false).map_err(err)?;
    let ids = dups::expand(&song_ids, if hide { &shown } else { &hidden });
    if hide {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let n = db.hide_songs(&ids, now).map_err(err)?;
        drop(db);
        super::player::drop_hidden(&app, &ids);
        Ok(n)
    } else {
        db.unhide_songs(&ids).map_err(err)
    }
}

#[tauri::command(async)]
pub fn add_roots(paths: Vec<String>, state: State<'_, AppState>) -> Result<Vec<RootDto>, String> {
    let db = state.db();
    let mut online = state.online();
    for p in paths.iter().map(|p| normalize_root(p)).filter(|p| !p.is_empty()) {
        // optimistic until the next scan probes it
        online.insert(db.add_root(&p).map_err(err)?.id);
    }
    state.set_online(online.clone());
    roots_dto(&db, &online).map_err(err)
}

/// Async: the cascade delete of a large folder and the cover-cache prune take a while.
#[tauri::command(async)]
pub fn remove_root(id: i64, state: State<'_, AppState>) -> Result<Vec<RootDto>, String> {
    let dto = {
        let db = state.db();
        db.remove_root(id).map_err(err)?;
        state.mark_offline(id);
        roots_dto(&db, &state.online()).map_err(err)?
    };
    crate::cover::prune_with_db(&state);
    Ok(dto)
}

/// Starts a background probe + incremental scan of one folder (`root`) or of all folders;
/// during a running scan, queues one more pass.
#[tauri::command]
pub fn start_scan(root: Option<i64>, app: AppHandle) {
    spawn_scan_for(app, root);
}

/// Probes every root in parallel (each capped at 3 s).
pub fn probe_roots(roots: &[Root]) -> HashSet<i64> {
    let handles: Vec<_> = roots
        .iter()
        .map(|r| {
            let (id, path) = (r.id, r.path.clone());
            std::thread::spawn(move || (id, root_online(Path::new(&path), PROBE_TIMEOUT)))
        })
        .collect();
    handles.into_iter().filter_map(|h| h.join().ok()).filter(|(_, ok)| *ok).map(|(id, _)| id).collect()
}

/// One scan thread at a time. A request made while a scan runs queues exactly one more pass,
/// so a folder added mid-scan (or during the startup probe) is still scanned. A pass covers one
/// folder or all of them (`None`); queued requests for different folders widen to all.
#[derive(Debug, Default)]
pub struct ScanGate(Mutex<GateState>);

#[derive(Debug, Default)]
struct GateState {
    running: bool,
    scope: Option<i64>,
    /// the queued pass, if any, and its scope
    pending: Option<Option<i64>>,
}

impl ScanGate {
    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Requests a scan of all folders; true when the caller must start a scan thread.
    pub fn request(&self) -> bool {
        self.request_for(None)
    }
    /// Requests a scan of one folder (`None` = all); true when the caller must start a thread.
    pub fn request_for(&self, root: Option<i64>) -> bool {
        let mut g = self.lock();
        if g.running {
            g.pending = Some(match g.pending {
                None => root,
                Some(p) if p == root => p,
                Some(_) => None,
            });
            false
        } else {
            g.running = true;
            g.scope = root;
            true
        }
    }
    pub fn is_running(&self) -> bool {
        self.lock().running
    }
    /// The folder the current pass covers (`None` = all).
    pub fn scope(&self) -> Option<i64> {
        self.lock().scope
    }
    /// Called by the scan thread after each pass; true means run another pass.
    pub fn finish(&self) -> bool {
        let mut g = self.lock();
        if let Some(next) = g.pending.take() {
            g.scope = next;
            true
        } else {
            g.running = false;
            g.scope = None;
            false
        }
    }
    /// The scan thread could not start or panicked.
    pub fn abort(&self) {
        *self.lock() = GateState::default();
    }
    pub fn running(&self) -> bool {
        self.lock().running
    }
}

/// Releases the gate if the scan thread panics (normal exits go through `finish`).
struct PanicGuard<'a>(&'a AppState);
impl Drop for PanicGuard<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.scan.abort();
        }
    }
}

/// Relaxed fsync while a scan pass runs; restored on every exit path, including panic.
struct BulkGuard<'a>(&'a AppState);
impl Drop for BulkGuard<'_> {
    fn drop(&mut self) {
        let _ = self.0.db().set_bulk(false);
    }
}

fn scan_pass(app: &AppHandle, state: &AppState) {
    let _ = state.db().set_bulk(true);
    let _bulk = BulkGuard(state);
    let only = state.scan.scope();
    let mut roots = state.db().roots().unwrap_or_default();
    roots.retain(|r| only.map_or(true, |id| id == r.id));
    let probed = probe_roots(&roots);
    // a single-folder pass leaves the other folders' online state as it was
    let online = match only {
        None => probed,
        Some(id) => {
            let mut all = state.online();
            all.remove(&id);
            all.extend(probed);
            all
        }
    };
    state.set_online(online.clone());
    if let Ok(dto) = roots_dto(&state.db(), &online) {
        let _ = app.emit("library://roots", dto);
    }
    let skip: Vec<PathBuf> = excluded(&state.db()).into_iter().map(PathBuf::from).collect();
    let rep = scan_shared(&state.db, &roots, &online, &skip, &mut |p| {
        let _ = app.emit("scan://progress", p);
    });
    super::player::follow_renames(app, &rep.moved);
    // drop thumbnails of files that changed, vanished or belong to removed folders
    crate::cover::prune_with_db(state);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = state.db().set_setting("scanned_at", &now.to_string());
    let mut saved = state.db().relink_missing().unwrap_or(0);
    let mut merged = 0;
    {
        let mut db = state.db();
        if let Ok((lib, groups, _)) = library_parts(&db, &online, false) {
            saved += adopt_spares(&mut db, &lib, &groups).unwrap_or(0);
            merged = newly_merged(&db, &lib);
        }
    }
    if saved > 0 {
        changed_saved(app);
    }
    let _ = app.emit("scan://finished", ScanFinished { count: rep.count, skipped: rep.skipped, renamed: rep.renamed, root: only, merged });
    crate::loudness::wake(app);
    crate::netcover::wake(app);
}

pub fn spawn_scan(app: AppHandle) {
    spawn_scan_for(app, None);
}

fn spawn_scan_for(app: AppHandle, root: Option<i64>) {
    if !app.state::<AppState>().scan.request_for(root) {
        return;
    }
    let app2 = app.clone();
    let spawned = std::thread::Builder::new()
        .name("linger-scan".into())
        .spawn(move || {
            let app = app2;
            let state = app.state::<AppState>();
            let _guard = PanicGuard(&state);
            loop {
                scan_pass(&app, &state);
                if !state.scan.finish() {
                    break;
                }
            }
        });
    if spawned.is_err() {
        app.state::<AppState>().scan.abort();
    }
}

/// Settings key: JSON list of absolute folders the scan leaves out.
pub const EXCLUDED_KEY: &str = "excluded_folders";

/// Folders the scan leaves out (absolute paths); `None` when never set.
pub fn excluded_setting(db: &Db) -> Option<Vec<String>> {
    db.setting(EXCLUDED_KEY).ok().flatten().and_then(|v| serde_json::from_str(&v).ok())
}

pub fn excluded(db: &Db) -> Vec<String> {
    excluded_setting(db).unwrap_or_default()
}

/// Saves the skipped folders: normalized, without blanks or duplicates, sorted.
pub fn set_excluded(db: &Db, paths: &[String]) -> crate::db::Result<Vec<String>> {
    let mut v: Vec<String> = paths.iter().map(|p| normalize_root(p)).filter(|p| !p.is_empty()).collect();
    v.sort();
    v.dedup();
    db.set_setting(EXCLUDED_KEY, &serde_json::to_string(&v).unwrap_or_else(|_| "[]".into()))?;
    Ok(v)
}

#[tauri::command(async)]
pub fn excluded_folders(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(excluded(&state.db()))
}

/// Replaces the list of skipped folders. The caller starts a scan to apply it.
#[tauri::command(async)]
pub fn set_excluded_folders(paths: Vec<String>, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    set_excluded(&state.db(), &paths).map_err(err)
}

/// Shows a music folder in File Explorer or Finder. Only folders already in the library can be opened.
#[tauri::command(async)]
pub fn open_root(id: i64, state: State<'_, AppState>) -> Result<(), String> {
    let roots = state.db().roots().map_err(|e| e.to_string())?;
    let root = roots.into_iter().find(|r| r.id == id).ok_or("settings.openFailed")?;
    if !Path::new(&root.path).is_dir() {
        return Err("settings.openFailed".into());
    }
    super::app::open_in_system(&root.path).map_err(|_| "settings.openFailed".to_string())
}

/// Swaps title and artist for songs the automatic rule got wrong. Files are not changed.
#[tauri::command(async)]
pub fn swap_title_artist(song_ids: Vec<String>, state: State<'_, AppState>) -> Result<usize, String> {
    let mut db = state.db();
    // all copies of a merged song, so they stay together
    let (_, shown, _) = library_parts(&db, &state.online(), false).map_err(err)?;
    db.swap_names(&dups::expand(&song_ids, &shown)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{song_id, FileMeta, NewSong};

    #[test]
    fn scan_gate_queues_one_more_pass() {
        let g = ScanGate::default();
        assert!(g.request(), "first request starts a thread");
        assert!(!g.request(), "second request is queued");
        assert!(!g.request(), "requests coalesce");
        assert!(g.finish(), "queued request runs another pass");
        assert!(!g.finish(), "then the thread stops");
        assert!(!g.running());
        assert!(g.request(), "idle again: a new request starts a thread");
        g.abort();
        assert!(!g.running());
        assert!(g.request());
    }

    #[test]
    fn scan_gate_tracks_folder_scope() {
        let g = ScanGate::default();
        assert!(g.request_for(Some(7)), "idle: starts a pass for folder 7");
        assert_eq!(g.scope(), Some(7));
        assert!(!g.request_for(Some(7)));
        assert!(g.finish(), "same folder queued");
        assert_eq!(g.scope(), Some(7));
        assert!(!g.request_for(Some(8)));
        assert!(!g.request_for(Some(9)), "two different folders widen to a full pass");
        assert!(g.finish());
        assert_eq!(g.scope(), None);
        assert!(!g.finish());
        assert!(g.request_for(Some(3)));
        assert!(!g.request(), "a full request during a folder pass stays full");
        assert!(g.finish());
        assert_eq!(g.scope(), None);
        assert!(!g.finish());
        assert!(!g.running());
    }

    #[test]
    fn normalize_root_cases() {
        let cases = [
            (r"D:\m\", r"D:\m"),
            (r"D:\m", r"D:\m"),
            (r"  D:\m\\ ", r"D:\m"),
            (r"D:\", r"D:\"),
            (r"D:", r"D:\"),
            (r"\\nas\music\", r"\\nas\music\"),
            (r"\\nas\music", r"\\nas\music\"),
            (r"\\nas\music\Kai\", r"\\nas\music\Kai"),
            ("/", "/"),
            ("/mnt/m/", "/mnt/m"),
            ("   ", ""),
        ];
        for (i, o) in cases {
            assert_eq!(normalize_root(i), o, "{i:?}");
        }
    }

    #[test]
    fn dtos() {
        let mut db = Db::open_in_memory().unwrap();
        let r1 = db.add_root("D:/m").unwrap();
        let r2 = db.add_root("E:/n").unwrap();
        let m = |rel: &str| FileMeta { tag_title: String::new(), tag_artist: String::new(), rel: rel.into(), ext: "flac".into(), size: 7, mtime: 1, codec: "flac".into(),
            bitrate: 900, duration: 10.0, cover: 2, cue_sig: None };
        let s = |root: &str, rel: &str, a: &str, n: u32, st: u64| NewSong { id: song_id(root, rel, st), title: format!("t{n}"),
            artist: a.into(), album: "b".into(), track: n, start_ms: st, end_ms: None, duration: 2.5 };
        db.replace_file(r1.id, &m("x.flac"), &[s("D:/m", "x.flac", "Z", 2, 0)]).unwrap();
        db.replace_file(r2.id, &m("y.flac"), &[s("E:/n", "y.flac", "A", 1, 0), s("E:/n", "y.flac", "A", 2, 3000)]).unwrap();
        db.set_setting("scanned_at", "1700000000").unwrap();
        let online = HashSet::from([r1.id]);

        let roots = roots_dto(&db, &online).unwrap();
        assert_eq!(roots, vec![
            RootDto { id: r1.id, path: "D:/m".into(), online: true, count: 1 },
            RootDto { id: r2.id, path: "E:/n".into(), online: false, count: 2 },
        ]);

        let lib = library_dto(&db, &online, true).unwrap();
        assert_eq!(lib.scanned_at, Some(1_700_000_000));
        assert!(lib.ffmpeg);
        assert_eq!(lib.songs.len(), 3);
        // sorted like the web version: artist, album, track, title
        assert_eq!(lib.songs.iter().map(|s| (s.a.as_str(), s.n)).collect::<Vec<_>>(), [("A", 1), ("A", 2), ("Z", 2)]);
        let x = &lib.songs[1];
        assert_eq!((x.st, x.s, x.r, x.p.as_str(), x.f.as_str(), x.c.as_str(), x.br, x.z, x.pc, x.av),
                   (3000, 2.5, r2.id, "y.flac", "flac", "flac", 900, 7, 2, false));
        assert!(lib.songs[2].av);

        let json = serde_json::to_value(&lib.songs[0]).unwrap();
        for k in ["id", "t", "a", "b", "n", "s", "c", "f", "br", "z", "pc", "r", "p", "st", "av"] {
            assert!(json.get(k).is_some(), "{k}");
        }
    }
    #[test]
    fn songs_without_cover_show_one_found_online() {
        let mut db = Db::open_in_memory().unwrap();
        let r = db.add_root("D:/m").unwrap();
        let m = |rel: &str, cover: u8| FileMeta { tag_title: String::new(), tag_artist: String::new(), rel: rel.into(), ext: "mp3".into(), size: 7, mtime: 1,
            codec: "mp3".into(), bitrate: 320, duration: 10.0, cover, cue_sig: None };
        let s = |rel: &str, t: &str, b: &str| NewSong { id: song_id("D:/m", rel, 0), title: t.into(), artist: "周杰伦".into(), album: b.into(),
            track: 1, start_ms: 0, end_ms: None, duration: 10.0 };
        db.replace_file(r.id, &m("a.mp3", 0), &[s("a.mp3", "晴天", "叶惠美")]).unwrap();
        db.replace_file(r.id, &m("b.mp3", 0), &[s("b.mp3", "东风破", "叶惠美")]).unwrap();
        db.replace_file(r.id, &m("c.mp3", 0), &[s("c.mp3", "稻香", "魔杰座")]).unwrap();
        db.replace_file(r.id, &m("d.mp3", 1), &[s("d.mp3", "七里香", "叶惠美")]).unwrap();
        db.put_net_cover(&crate::netcover::key_of("x", "周杰伦", "叶惠美").unwrap(), "ok", Some("netease"), 1).unwrap();
        db.put_net_cover(&crate::netcover::key_of("稻香", "周杰伦", "魔杰座").unwrap(), "none", None, 1).unwrap();
        let lib = library_dto(&db, &HashSet::new(), false).unwrap();
        let pc = |t: &str| lib.songs.iter().find(|s| s.t == t).unwrap().pc;
        assert_eq!((pc("晴天"), pc("东风破"), pc("稻香"), pc("七里香")), (3, 3, 0, 1));
    }
    #[test]
    fn hidden_songs_leave_the_library_list() {
        let mut db = Db::open_in_memory().unwrap();
        let r = db.add_root("D:/m").unwrap();
        let m = |rel: &str| FileMeta { tag_title: String::new(), tag_artist: String::new(), rel: rel.into(), ext: "mp3".into(), size: 7, mtime: 1,
            codec: "mp3".into(), bitrate: 320, duration: 10.0, cover: 0, cue_sig: None };
        let s = |rel: &str, t: &str| NewSong { id: song_id("D:/m", rel, 0), title: t.into(), artist: "A".into(), album: String::new(),
            track: 1, start_ms: 0, end_ms: None, duration: 10.0 };
        db.replace_file(r.id, &m("a.mp3"), &[s("a.mp3", "a")]).unwrap();
        db.replace_file(r.id, &m("rec.m4a"), &[s("rec.m4a", "rec")]).unwrap();
        db.hide_songs(&[song_id("D:/m", "rec.m4a", 0)], 1).unwrap();
        let lib = library_dto(&db, &HashSet::new(), false).unwrap();
        assert_eq!(lib.songs.iter().map(|s| s.t.as_str()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(lib.hidden.iter().map(|s| s.t.as_str()).collect::<Vec<_>>(), ["rec"]);
    }

    #[test]
    fn duplicates_show_once_and_keep_favorites_and_playlists() {
        let mut db = Db::open_in_memory().unwrap();
        let r1 = db.add_root("D:/m").unwrap();
        let r2 = db.add_root("E:/dl").unwrap();
        let m = |rel: &str, codec: &str, br: u32, size: u64, dur: f64| FileMeta { tag_title: String::new(), tag_artist: String::new(), rel: rel.into(),
            ext: codec.into(), size, mtime: 1, codec: codec.into(), bitrate: br, duration: dur, cover: 0, cue_sig: None };
        let s = |root: &str, rel: &str, t: &str, dur: f64| NewSong { id: song_id(root, rel, 0), title: t.into(), artist: "雨白春".into(),
            album: String::new(), track: 1, start_ms: 0, end_ms: None, duration: dur };
        db.replace_file(r1.id, &m("a.flac", "flac", 900, 30, 200.0), &[s("D:/m", "a.flac", "故空时", 200.0)]).unwrap();
        db.replace_file(r2.id, &m("a.mp3", "mp3", 320, 8, 201.2), &[s("E:/dl", "a.mp3", "故空时", 201.2)]).unwrap();
        db.replace_file(r2.id, &m("b.mp3", "mp3", 320, 9, 100.0), &[s("E:/dl", "b.mp3", "夜海北色", 100.0)]).unwrap();
        let (flac, mp3) = (song_id("D:/m", "a.flac", 0), song_id("E:/dl", "a.mp3", 0));
        // saved on the copy that ends up spare
        db.set_favorites(&[mp3.clone()], true, 5).unwrap();
        let pl = db.create_playlist("p", 1).unwrap();
        db.playlist_add(pl, &[mp3.clone(), flac.clone()], 2).unwrap();
        let online = HashSet::from([r1.id, r2.id]);

        let (lib, groups, _) = library_parts(&db, &online, false).unwrap();
        assert!(lib.merge);
        assert_eq!(lib.songs.len(), 2);
        assert_eq!(lib.copies.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), [mp3.as_str()]);
        assert_eq!(lib.dups.len(), 1);
        assert_eq!(lib.dups[0].ids, [flac.clone(), mp3.clone()]);
        assert!(adopt_spares(&mut db, &lib, &groups).unwrap() > 0);
        assert_eq!(db.favorites().unwrap().iter().map(|f| f.song_id.as_str()).collect::<Vec<_>>(), [flac.as_str()]);
        assert_eq!(db.playlist_items(pl).unwrap().iter().map(|i| i.song_id.as_str()).collect::<Vec<_>>(), [flac.as_str()]);
        assert_eq!(newly_merged(&db, &lib), 1);
        assert_eq!(newly_merged(&db, &lib), 0);

        // the user picks the mp3: it is shown and everything follows it
        db.set_dup_keep(&lib.dups[0].k, Some(&mp3)).unwrap();
        let (lib, groups, _) = library_parts(&db, &online, false).unwrap();
        assert!(lib.dups[0].pick);
        assert!(lib.songs.iter().any(|s| s.id == mp3));
        adopt_spares(&mut db, &lib, &groups).unwrap();
        assert_eq!(db.favorites().unwrap()[0].song_id, mp3);

        // shown apart: both copies are in the list, nothing moves
        db.set_dup_split(&lib.dups[0].k, true).unwrap();
        let (lib, groups, _) = library_parts(&db, &online, false).unwrap();
        assert_eq!((lib.songs.len(), lib.copies.len(), lib.dups[0].split), (3, 0, true));
        assert_eq!(adopt_spares(&mut db, &lib, &groups).unwrap(), 0);
        db.set_dup_split(&lib.dups[0].k, false).unwrap();

        // merging off: every copy on its own
        db.set_setting(crate::dups::SETTING, "0").unwrap();
        let lib = library_dto(&db, &online, false).unwrap();
        assert_eq!((lib.merge, lib.songs.len(), lib.dups.len()), (false, 3, 0));
        db.set_setting(crate::dups::SETTING, "1").unwrap();

        // the shown file is deleted: its favorite and playlist item go to the copy that is left
        db.delete_files(r2.id, &["a.mp3".into()]).unwrap();
        let (lib, groups, _) = library_parts(&db, &online, false).unwrap();
        assert!(lib.dups.is_empty());
        adopt_spares(&mut db, &lib, &groups).unwrap();
        assert_eq!(db.favorites().unwrap()[0].song_id, flac);
        assert_eq!(db.playlist_items(pl).unwrap().iter().map(|i| i.song_id.as_str()).collect::<Vec<_>>(), [flac.as_str()]);
    }

    #[test]
    fn hidden_copies_show_once_in_the_hidden_list() {
        let mut db = Db::open_in_memory().unwrap();
        let r = db.add_root("D:/m").unwrap();
        let m = |rel: &str| FileMeta { tag_title: String::new(), tag_artist: String::new(), rel: rel.into(), ext: "mp3".into(), size: 7, mtime: 1,
            codec: "mp3".into(), bitrate: 320, duration: 10.0, cover: 0, cue_sig: None };
        let s = |rel: &str| NewSong { id: song_id("D:/m", rel, 0), title: "t".into(), artist: "A".into(), album: String::new(),
            track: 1, start_ms: 0, end_ms: None, duration: 10.0 };
        db.replace_file(r.id, &m("a.mp3"), &[s("a.mp3")]).unwrap();
        db.replace_file(r.id, &m("b.mp3"), &[s("b.mp3")]).unwrap();
        let (_, shown, _) = library_parts(&db, &HashSet::new(), false).unwrap();
        let ids = crate::dups::expand(&[song_id("D:/m", "a.mp3", 0)], &shown);
        assert_eq!(ids.len(), 2);
        db.hide_songs(&ids, 1).unwrap();
        let lib = library_dto(&db, &HashSet::new(), false).unwrap();
        assert_eq!((lib.songs.len(), lib.hidden.len(), lib.copies.len(), lib.dups.len()), (0, 1, 1, 0));
    }
}
