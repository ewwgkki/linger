//! Backups of playlists and favorites: JSON files in Linger's own data folder (`<data>/backups`),
//! made automatically at most once a day when something changed, or by hand. Restoring replaces
//! all playlists and favorites, after first backing up the current ones. Nothing is ever written
//! outside that folder, and never into a music folder.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::playlists::PlaylistsChanged;
use crate::db::{Db, FavRow, SavedList, Snapshot};
use crate::import::matcher::{LibSong, Matcher};
use crate::import::Track;
use crate::state::AppState;

const FORMAT: &str = "linger-backup";
const VERSION: u32 = 1;
/// Backups kept; older ones are deleted.
pub const KEEP: usize = 30;
const PREFIX: &str = "Linger-backup-";
const DAY: i64 = 24 * 60 * 60;
const MAX_FILE: u64 = 20 * 1024 * 1024;
const FIRST_CHECK: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

const INVALID: &str = "backup.invalid";
const NEWER: &str = "backup.newer";
const READ_FAILED: &str = "backup.readFailed";
const WRITE_FAILED: &str = "backup.writeFailed";
const OPEN_FAILED: &str = "settings.openFailed";

pub const AUTO: &str = "auto";
pub const MANUAL: &str = "manual";
pub const BEFORE_RESTORE: &str = "restore";

/// One song as saved: its library id plus enough to find it again on another computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub added: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct List {
    #[serde(default)]
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub created: i64,
    #[serde(default)]
    pub updated: i64,
    pub songs: Vec<Song>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Backup {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub app: String,
    pub created: i64,
    #[serde(default)]
    pub reason: String,
    pub playlists: Vec<List>,
    pub favorites: Vec<Song>,
}

impl Backup {
    fn is_empty(&self) -> bool {
        self.playlists.is_empty() && self.favorites.is_empty()
    }
    fn same_content(&self, other: &Backup) -> bool {
        self.playlists == other.playlists && self.favorites == other.favorites
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BackupInfo {
    pub file: String,
    pub created: i64,
    pub reason: String,
    pub playlists: usize,
    pub favorites: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RestoreReport {
    pub playlists: usize,
    pub favorites: usize,
    /// songs found again by title, artist and duration (another computer or a moved file)
    pub relinked: usize,
    /// songs not in the library; they stay listed and play once they are back
    pub missing: usize,
}

fn info(file: String, b: &Backup) -> BackupInfo {
    BackupInfo { file, created: b.created, reason: b.reason.clone(), playlists: b.playlists.len(), favorites: b.favorites.len() }
}

fn song_of(r: FavRow) -> Song {
    Song { id: r.song_id, title: r.snap.title, artist: r.snap.artist, album: r.snap.album, duration: r.snap.duration, size: r.snap.size, added: r.added }
}

fn row_of(s: &Song) -> FavRow {
    FavRow {
        song_id: s.id.clone(),
        snap: Snapshot { title: s.title.clone(), artist: s.artist.clone(), album: s.album.clone(), duration: s.duration, size: s.size },
        added: s.added,
    }
}

/// The current playlists and favorites.
pub fn snapshot(db: &Db, now: i64, app: &str, reason: &str) -> Result<Backup, String> {
    let lists = db.saved_lists().map_err(|e| e.to_string())?;
    let favorites = db.favorites().map_err(|e| e.to_string())?;
    Ok(Backup {
        format: FORMAT.into(),
        version: VERSION,
        app: app.into(),
        created: now,
        reason: reason.into(),
        playlists: lists
            .into_iter()
            .map(|l| List { id: l.id, name: l.name, created: l.created, updated: l.updated, songs: l.items.into_iter().map(song_of).collect() })
            .collect(),
        favorites: favorites.into_iter().map(song_of).collect(),
    })
}

pub fn dir_of(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

/// (year, month, day, hour, minute, second) in UTC.
fn civil(secs: i64) -> (i64, u32, u32, u32, u32, u32) {
    let days = secs.div_euclid(DAY);
    let rem = secs.rem_euclid(DAY);
    // Howard Hinnant's days-to-civil
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, (rem / 3600) as u32, (rem % 3600 / 60) as u32, (rem % 60) as u32)
}

/// `Linger-backup-2026-12-05-232051.json` (UTC), so names sort by time.
fn name_for(secs: i64) -> String {
    let (y, m, d, hh, mm, ss) = civil(secs);
    format!("{PREFIX}{y:04}-{m:02}-{d:02}-{hh:02}{mm:02}{ss:02}.json")
}

/// A plain backup file name (no folders), as made by `name_for`.
pub fn is_backup_name(name: &str) -> bool {
    name.len() == PREFIX.len() + 22
        && name.starts_with(PREFIX)
        && name.ends_with(".json")
        && name[PREFIX.len()..name.len() - 5].bytes().all(|b| b.is_ascii_digit() || b == b'-')
}

/// Backup file names, oldest first.
fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| is_backup_name(n))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Writes a new backup file and returns its name. Never replaces an existing file.
pub fn write(dir: &Path, b: &Backup) -> Result<String, String> {
    let fail = |e: std::io::Error| {
        eprintln!("linger: backup: {e}");
        WRITE_FAILED.to_string()
    };
    std::fs::create_dir_all(dir).map_err(fail)?;
    let mut t = b.created;
    while dir.join(name_for(t)).exists() {
        t += 1;
    }
    let name = name_for(t);
    let body = serde_json::to_vec_pretty(b).map_err(|_| WRITE_FAILED.to_string())?;
    let tmp = dir.join(format!(".{name}.tmp"));
    std::fs::write(&tmp, body).map_err(fail)?;
    if let Err(e) = std::fs::rename(&tmp, dir.join(&name)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(fail(e));
    }
    Ok(name)
}

/// Deletes all but the newest `keep` backups. Other files in the folder are left alone.
pub fn prune(dir: &Path, keep: usize) {
    let all = names(dir);
    for n in &all[..all.len().saturating_sub(keep)] {
        if let Err(e) = std::fs::remove_file(dir.join(n)) {
            eprintln!("linger: backup cleanup: {e}");
        }
    }
}

pub fn read(path: &Path) -> Result<Backup, String> {
    let meta = std::fs::metadata(path).map_err(|_| READ_FAILED.to_string())?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err(INVALID.into());
    }
    let bytes = std::fs::read(path).map_err(|_| READ_FAILED.to_string())?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| INVALID.to_string())?;
    if v.get("format").and_then(|f| f.as_str()) != Some(FORMAT) {
        return Err(INVALID.into());
    }
    if v.get("version").and_then(|n| n.as_u64()).is_some_and(|n| n > u64::from(VERSION)) {
        return Err(NEWER.into());
    }
    serde_json::from_value(v).map_err(|_| INVALID.to_string())
}

/// Backups, newest first. Unreadable files are left out.
pub fn list(dir: &Path) -> Vec<BackupInfo> {
    names(dir).into_iter().rev().filter_map(|n| read(&dir.join(&n)).ok().map(|b| info(n, &b))).collect()
}

/// Backs up when there is something to keep, it changed since the newest backup, and that backup
/// is at least a day old. Returns the new file name.
pub fn auto(db: &Db, dir: &Path, now: i64, app: &str) -> Result<Option<String>, String> {
    let current = snapshot(db, now, app, AUTO)?;
    if current.is_empty() {
        return Ok(None);
    }
    if let Some(newest) = names(dir).last().and_then(|n| read(&dir.join(n)).ok()) {
        let recent = newest.created <= now && now - newest.created < DAY;
        if recent || newest.same_content(&current) {
            return Ok(None);
        }
    }
    let name = write(dir, &current)?;
    prune(dir, KEEP);
    Ok(Some(name))
}

/// Replaces all playlists and favorites with the backup's, after backing up the current ones.
/// Songs missing from the library are looked up by title, artist and duration; songs not found
/// stay listed with their saved details.
pub fn restore(db: &mut Db, b: &Backup, dir: &Path, now: i64, app: &str) -> Result<RestoreReport, String> {
    let current = snapshot(db, now, app, BEFORE_RESTORE)?;
    if !current.is_empty() {
        write(dir, &current)?;
        prune(dir, KEEP);
    }
    let songs = db.all_songs().map_err(|e| e.to_string())?;
    let by_id: HashMap<&str, &crate::db::SongRow> = songs.iter().map(|s| (s.id.as_str(), s)).collect();
    let matcher = Matcher::new(
        songs
            .iter()
            .map(|s| LibSong { id: &s.id, title: &s.title, artist: &s.artist, duration: s.duration, quality: s.bitrate })
            .collect(),
    );
    let (mut relinked, mut missing) = (0, 0);
    let mut resolve = |s: &Song| -> FavRow {
        if by_id.contains_key(s.id.as_str()) {
            return row_of(s);
        }
        let track = Track {
            title: s.title.clone(),
            artists: vec![s.artist.clone()],
            album: s.album.clone(),
            duration_ms: (s.duration > 0.0).then(|| (s.duration * 1000.0).round() as u64),
        };
        match matcher.find(&track).and_then(|id| by_id.get(id)) {
            Some(lib) => {
                relinked += 1;
                FavRow {
                    song_id: lib.id.clone(),
                    snap: Snapshot { title: lib.title.clone(), artist: lib.artist.clone(), album: lib.album.clone(), duration: lib.duration, size: lib.size },
                    added: s.added,
                }
            }
            None => {
                missing += 1;
                row_of(s)
            }
        }
    };
    let lists: Vec<SavedList> = b
        .playlists
        .iter()
        .map(|l| SavedList { id: l.id, name: l.name.clone(), created: l.created, updated: l.updated, items: l.songs.iter().map(&mut resolve).collect() })
        .collect();
    let favorites: Vec<FavRow> = b.favorites.iter().map(&mut resolve).collect();
    db.replace_saved(&lists, &favorites).map_err(|e| e.to_string())?;
    let unique: HashSet<&str> = favorites.iter().map(|f| f.song_id.as_str()).collect();
    Ok(RestoreReport { playlists: lists.len(), favorites: unique.len(), relinked, missing })
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn version(app: &AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Checks soon after start, then every few hours while Linger keeps running.
pub fn init(app: &AppHandle) {
    let h = app.clone();
    let started = std::thread::Builder::new().name("linger-backup".into()).spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            let state = h.state::<AppState>();
            let dir = dir_of(&state.data_dir);
            let result = auto(&state.db(), &dir, now(), &version(&h));
            if let Err(e) = result {
                eprintln!("linger: automatic backup: {e}");
            }
            std::thread::sleep(EVERY);
        }
    });
    if let Err(e) = started {
        eprintln!("linger: cannot start backups: {e}");
    }
}

#[tauri::command(async)]
pub fn backup_list(state: State<'_, AppState>) -> Vec<BackupInfo> {
    list(&dir_of(&state.data_dir))
}

#[tauri::command(async)]
pub fn backup_now(app: AppHandle, state: State<'_, AppState>) -> Result<BackupInfo, String> {
    let dir = dir_of(&state.data_dir);
    let b = snapshot(&state.db(), now(), &version(&app), MANUAL)?;
    let name = write(&dir, &b)?;
    prune(&dir, KEEP);
    Ok(info(name, &b))
}

/// Restores `file` (a backup in Linger's folder) or `path` (a backup file chosen by the user).
#[tauri::command(async)]
pub fn backup_restore(file: Option<String>, path: Option<String>, app: AppHandle, state: State<'_, AppState>) -> Result<RestoreReport, String> {
    let dir = dir_of(&state.data_dir);
    let b = match (file, path) {
        (Some(f), _) if is_backup_name(&f) => read(&dir.join(f))?,
        (None, Some(p)) => read(Path::new(&p))?,
        _ => return Err(INVALID.into()),
    };
    let report = restore(&mut state.db(), &b, &dir, now(), &version(&app))?;
    let _ = app.emit("playlists://changed", PlaylistsChanged { id: None, favorites: true });
    Ok(report)
}

#[tauri::command(async)]
pub fn backup_open_folder(state: State<'_, AppState>) -> Result<(), String> {
    let dir = dir_of(&state.data_dir);
    std::fs::create_dir_all(&dir).map_err(|_| OPEN_FAILED.to_string())?;
    crate::commands::app::open_in_system(&dir.to_string_lossy()).map_err(|e| {
        eprintln!("linger: open backups: {e}");
        OPEN_FAILED.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{song_id, FileMeta, NewSong};

    /// Two songs in one file under `root`; returns their ids.
    fn library(db: &mut Db, root: &str) -> Vec<String> {
        let r = db.add_root(root).unwrap();
        let m = FileMeta { tag_title: String::new(), tag_artist: String::new(), rel: "x.flac".into(), ext: "flac".into(), size: 7, mtime: 1,
            codec: "flac".into(), bitrate: 900, duration: 10.0, cover: 0, cue_sig: None };
        let s = |t: &str, a: &str, st: u64| NewSong { id: song_id(root, "x.flac", st), title: t.into(), artist: a.into(),
            album: "B".into(), track: 1, start_ms: st, end_ms: None, duration: 180.0 };
        db.replace_file(r.id, &m, &[s("晴天", "周杰伦", 0), s("Yesterday", "The Beatles", 3000)]).unwrap();
        vec![song_id(root, "x.flac", 0), song_id(root, "x.flac", 3000)]
    }

    /// One playlist (both songs plus one that left the library) and one favorite.
    fn saved(db: &mut Db, ids: &[String]) -> i64 {
        let p = db.create_playlist("Mix", 100).unwrap();
        db.playlist_add(p, &[ids[1].clone(), ids[0].clone()], 100).unwrap();
        db.set_favorites(&[ids[0].clone()], true, 200).unwrap();
        db.conn().execute(
            "INSERT INTO playlist_items(playlist_id,pos,song_id,title,artist,album,duration,size,added)
             VALUES(?1,9,'gone','Gone','Nobody','Lost',201.0,5,100)", [p]).unwrap();
        p
    }

    fn state(db: &Db) -> (Vec<SavedList>, Vec<FavRow>) {
        (db.saved_lists().unwrap(), db.favorites().unwrap())
    }

    #[test]
    fn dates_and_names() {
        assert_eq!(civil(0), (1970, 1, 1, 0, 0, 0));
        assert_eq!(civil(1_796_512_851), (2026, 12, 5, 23, 20, 51));
        assert_eq!(civil(951_782_400), (2000, 2, 29, 0, 0, 0));
        assert_eq!(name_for(1_796_512_851), "Linger-backup-2026-12-05-232051.json");
        assert!(is_backup_name("Linger-backup-2026-12-05-232051.json"));
        for bad in ["Linger-backup-../../x.json", "Linger-backup-2026-12-05-23205/.json", "notes.json", "Linger-backup-2026-12-05-232051.json.tmp"] {
            assert!(!is_backup_name(bad), "{bad}");
        }
    }

    #[test]
    fn backup_and_restore_give_back_the_same_lists() {
        let mut db = Db::open_in_memory().unwrap();
        let ids = library(&mut db, "D:/m");
        saved(&mut db, &ids);
        let before = state(&db);
        let dir = tempfile::tempdir().unwrap();
        let name = write(dir.path(), &snapshot(&db, 1000, "0.9.2", MANUAL).unwrap()).unwrap();
        let b = read(&dir.path().join(&name)).unwrap();
        assert_eq!((b.playlists.len(), b.playlists[0].songs.len(), b.favorites.len()), (1, 3, 1));

        let mut fresh = Db::open_in_memory().unwrap();
        library(&mut fresh, "D:/m");
        let r = restore(&mut fresh, &b, dir.path(), 2000, "0.9.2").unwrap();
        assert_eq!(r, RestoreReport { playlists: 1, favorites: 1, relinked: 0, missing: 1 });
        assert_eq!(state(&fresh), before);
    }

    #[test]
    fn restore_on_another_computer_finds_songs_by_name() {
        let mut db = Db::open_in_memory().unwrap();
        let ids = library(&mut db, "\\\\NAS\\music");
        saved(&mut db, &ids);
        let b = snapshot(&db, 1000, "0.9.2", AUTO).unwrap();

        let mut mac = Db::open_in_memory().unwrap();
        let mac_ids = library(&mut mac, "/Volumes/music");
        let dir = tempfile::tempdir().unwrap();
        let r = restore(&mut mac, &b, dir.path(), 2000, "0.9.2").unwrap();
        assert_eq!((r.relinked, r.missing), (3, 1));
        let items: Vec<String> = mac.saved_lists().unwrap()[0].items.iter().map(|i| i.song_id.clone()).collect();
        assert_eq!(items, vec![mac_ids[1].clone(), mac_ids[0].clone(), "gone".to_string()]);
        assert_eq!(mac.favorites().unwrap()[0].song_id, mac_ids[0]);
        assert!(list(dir.path()).is_empty(), "nothing to back up before restoring into an empty library");
    }

    #[test]
    fn restore_backs_up_the_current_lists_first() {
        let mut db = Db::open_in_memory().unwrap();
        let ids = library(&mut db, "D:/m");
        let empty = snapshot(&db, 10, "0.9.2", MANUAL).unwrap();
        saved(&mut db, &ids);
        let before = state(&db);
        let dir = tempfile::tempdir().unwrap();
        restore(&mut db, &empty, dir.path(), 3000, "0.9.2").unwrap();
        assert!(db.playlists().unwrap().is_empty() && db.favorites().unwrap().is_empty());

        let backups = list(dir.path());
        assert_eq!(backups.len(), 1);
        assert_eq!((backups[0].reason.as_str(), backups[0].playlists, backups[0].favorites), (BEFORE_RESTORE, 1, 1));
        let undo = read(&dir.path().join(&backups[0].file)).unwrap();
        restore(&mut db, &undo, dir.path(), 4000, "0.9.2").unwrap();
        assert_eq!(state(&db), before);
    }

    #[test]
    fn automatic_backups_are_daily_and_only_when_changed() {
        let mut db = Db::open_in_memory().unwrap();
        let ids = library(&mut db, "D:/m");
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(auto(&db, dir.path(), 1000, "v").unwrap(), None, "nothing to keep yet");
        saved(&mut db, &ids);
        assert!(auto(&db, dir.path(), 1000, "v").unwrap().is_some());
        db.set_favorites(&[ids[1].clone()], true, 1500).unwrap();
        assert_eq!(auto(&db, dir.path(), 1000 + DAY - 1, "v").unwrap(), None, "less than a day");
        assert!(auto(&db, dir.path(), 1000 + DAY, "v").unwrap().is_some());
        assert_eq!(auto(&db, dir.path(), 1000 + 5 * DAY, "v").unwrap(), None, "unchanged");
        assert_eq!(list(dir.path()).len(), 2);
    }

    #[test]
    fn only_the_newest_backups_are_kept() {
        let mut db = Db::open_in_memory().unwrap();
        let ids = library(&mut db, "D:/m");
        saved(&mut db, &ids);
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.txt"), "mine").unwrap();
        let b = snapshot(&db, 5000, "v", MANUAL).unwrap();
        for _ in 0..KEEP + 3 {
            write(dir.path(), &b).unwrap();
        }
        prune(dir.path(), KEEP);
        let kept = names(dir.path());
        assert_eq!(kept.len(), KEEP);
        assert_eq!(kept[0], name_for(5003), "same-second backups get later names, oldest deleted");
        assert!(dir.path().join("notes.txt").exists());
    }

    #[test]
    fn bad_files_change_nothing() {
        let mut db = Db::open_in_memory().unwrap();
        let ids = library(&mut db, "D:/m");
        saved(&mut db, &ids);
        let before = state(&db);
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str, body: &str| {
            let p = dir.path().join(name);
            std::fs::write(&p, body).unwrap();
            p
        };
        assert_eq!(read(&file("a.json", "not json")), Err(INVALID.into()));
        assert_eq!(read(&file("b.json", r#"{"format":"other","version":1}"#)), Err(INVALID.into()));
        assert_eq!(read(&file("c.json", r#"{"format":"linger-backup","version":2}"#)), Err(NEWER.into()));
        assert_eq!(read(&file("d.json", r#"{"format":"linger-backup","version":1,"created":1}"#)), Err(INVALID.into()));
        assert_eq!(read(&dir.path().join("none.json")), Err(READ_FAILED.into()));
        assert_eq!(state(&db), before);
        assert!(list(dir.path()).is_empty());
    }
}
