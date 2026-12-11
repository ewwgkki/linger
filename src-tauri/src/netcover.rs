//! Covers from the internet for songs that have none (no embedded picture, no folder image).
//!
//! A background worker looks songs up on NetEase Cloud Music, then the iTunes Store, with the same
//! strict matching as online lyrics (same title, a shared artist, length within a few seconds), so a
//! doubtful match leaves the song without a cover rather than with a wrong one. One lookup serves a
//! whole album. Pictures are kept in Linger's own data folder (`netcovers/`); music files are never
//! written. Turned off in Settings, nothing is sent anywhere.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use crate::db::SongRow;
use crate::import::matcher::norm_title;
use crate::lyrics::online::{http_get, http_get_bytes, http_post_form, pick_best, pick_relaxed, Candidate, NetError, Query};
use crate::state::AppState;

pub const ENABLED_KEY: &str = "net_covers";
/// Raised whenever matching or the services improve: songs nothing was found for are tried again.
const MATCHER_VERSION: &str = "2";
const MATCHER_KEY: &str = "net_covers_matcher";
const DIR: &str = "netcovers";
/// A song nothing was found for is looked up again after this long (new releases, better tags).
const RETRY_NONE_SECS: i64 = 30 * 24 * 3600;
/// Between two lookups, to be gentle with the services.
const BETWEEN: Duration = Duration::from_millis(1200);
/// A pass stops after this many network failures in a row (offline); the next wake tries again.
const MAX_NET_ERRORS: u32 = 3;
const MAX_PICTURE: u64 = 8 * 1024 * 1024;
const SCAN_WAIT: Duration = Duration::from_secs(1);
/// After a pass stopped for want of a network, the library is looked through again this much later.
const RETRY_OFFLINE: Duration = Duration::from_secs(10 * 60);
const NETEASE_HEADERS: [(&str, &str); 2] = [("User-Agent", "Mozilla/5.0"), ("Referer", "https://music.163.com/")];

// ---------- keys and files ----------

/// Letters and digits only, lower case, traditional Chinese folded to simplified.
fn compact(s: &str) -> String {
    fast2s::convert(s).chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// What one lookup covers: the album when the song has artist and album tags, otherwise the song.
pub fn key_of(title: &str, artist: &str, album: &str) -> Option<String> {
    let (a, b) = (compact(artist), compact(album));
    if !a.is_empty() && !b.is_empty() {
        return Some(format!("b\u{1f}{a}\u{1f}{b}"));
    }
    let t = compact(&norm_title(title));
    (!t.is_empty()).then(|| format!("t\u{1f}{a}\u{1f}{t}"))
}

pub fn song_key(s: &SongRow) -> Option<String> {
    key_of(&s.title, &s.artist, &s.album)
}

fn file_name(key: &str) -> String {
    let mut h = sha1_smol::Sha1::new();
    h.update(key.as_bytes());
    format!("{}.jpg", &h.digest().to_string()[..16])
}

pub fn path_of(data_dir: &Path, key: &str) -> PathBuf {
    data_dir.join(DIR).join(file_name(key))
}

/// The online cover file of a song without its own cover, if one was found.
pub fn path_if_cached(data_dir: &Path, song: &SongRow) -> Option<PathBuf> {
    if song.cover != 0 {
        return None;
    }
    Some(path_of(data_dir, &song_key(song)?)).filter(|p| p.is_file())
}

pub fn read(data_dir: &Path, song: &SongRow) -> Option<Vec<u8>> {
    std::fs::read(path_if_cached(data_dir, song)?).ok()
}

/// Writes a picture (already a thumbnail) atomically.
fn store(data_dir: &Path, key: &str, jpg: &[u8]) -> bool {
    let dir = data_dir.join(DIR);
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let dest = path_of(data_dir, key);
    let tmp = dest.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, jpg).is_err() || std::fs::rename(&tmp, &dest).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

// ---------- services ----------

/// A search result with the address of its cover picture (in `ext_id`).
pub type Hit = Candidate;

/// NetEase song search: `result.songs[].al.picUrl`.
pub fn parse_netease(json: &str) -> Vec<Hit> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let Some(songs) = v.pointer("/result/songs").and_then(Value::as_array) else { return Vec::new() };
    songs.iter().filter_map(|s| {
        let pic = s.pointer("/al/picUrl").and_then(Value::as_str).filter(|u| !u.is_empty())?;
        let artist = s.get("ar").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.get("name")?.as_str()).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        Some(Hit {
            source: "netease".into(),
            ext_id: netease_picture(pic)?,
            title: s.get("name").and_then(Value::as_str).unwrap_or_default().into(),
            artist,
            album: s.pointer("/al/name").and_then(Value::as_str).unwrap_or_default().into(),
            dur: s.get("dt").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0,
            synced: true,
        })
    }).collect()
}

/// https, on NetEase's picture servers, at 600 px.
pub(crate) fn netease_picture(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split('/').next()?;
    if !host.ends_with(".music.126.net") {
        return None;
    }
    let base = rest.split('?').next()?;
    Some(format!("https://{base}?param=600y600"))
}

/// iTunes Search: `results[].artworkUrl100`, enlarged to 600 px. The Taiwan store is asked: the
/// mainland one answers nothing, and the others hardly carry Chinese music.
pub fn parse_itunes(json: &str) -> Vec<Hit> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let Some(items) = v.get("results").and_then(Value::as_array) else { return Vec::new() };
    items.iter().filter_map(|r| {
        let art = r.get("artworkUrl100").and_then(Value::as_str)?;
        Some(Hit {
            source: "itunes".into(),
            ext_id: itunes_picture(art)?,
            title: r.get("trackName").and_then(Value::as_str).unwrap_or_default().into(),
            artist: r.get("artistName").and_then(Value::as_str).unwrap_or_default().into(),
            album: r.get("collectionName").and_then(Value::as_str).unwrap_or_default().into(),
            dur: r.get("trackTimeMillis").and_then(Value::as_f64).unwrap_or(0.0) / 1000.0,
            synced: true,
        })
    }).collect()
}

pub(crate) fn itunes_picture(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let host = rest.split('/').next()?;
    if !host.ends_with(".mzstatic.com") {
        return None;
    }
    Some(url.replace("/100x100bb.", "/600x600bb."))
}

/// The matching hit's picture address: a hit from the song's own album first, then any matching
/// version of the song (same title, a shared artist or a close length).
pub fn choose(hits: &[Hit], q: &Query) -> Option<String> {
    // the Taiwan store writes traditional characters (半島鐵盒): compare in simplified
    let simp = |s: &str| fast2s::convert(s);
    let q = &Query { title: simp(&q.title), artist: simp(&q.artist), album: q.album.clone(), duration: q.duration };
    let hits: Vec<Hit> = hits.iter().map(|h| Hit { title: simp(&h.title), artist: simp(&h.artist), ..h.clone() }).collect();
    let hits = &hits[..];
    let album = compact(&q.album);
    let same_album: Vec<Hit> = if album.is_empty() {
        Vec::new()
    } else {
        hits.iter().filter(|h| compact(&h.album) == album).cloned().collect()
    };
    pick_best(&same_album, q)
        .or_else(|| pick_relaxed(&same_album, q))
        .or_else(|| pick_best(hits, q))
        .or_else(|| pick_relaxed(hits, q))
        .map(|h| h.ext_id.clone())
}

pub trait Source {
    fn name(&self) -> &'static str;
    fn search(&self, q: &Query) -> Result<Vec<Hit>, NetError>;
    fn download(&self, url: &str) -> Result<Option<Vec<u8>>, NetError>;
}

pub struct Netease;
impl Source for Netease {
    fn name(&self) -> &'static str { "netease" }
    fn search(&self, q: &Query) -> Result<Vec<Hit>, NetError> {
        let s = format!("{} {}", q.title, q.artist);
        let form = [("s", s.trim()), ("type", "1"), ("limit", "10"), ("offset", "0")];
        let body = http_post_form("https://music.163.com/api/cloudsearch/pc", &form, &NETEASE_HEADERS)?.ok_or(NetError)?;
        let v: Value = serde_json::from_str(&body).map_err(|_| NetError)?;
        if v.get("code").and_then(Value::as_i64) != Some(200) {
            return Err(NetError);
        }
        Ok(parse_netease(&body))
    }
    fn download(&self, url: &str) -> Result<Option<Vec<u8>>, NetError> {
        http_get_bytes(url, &NETEASE_HEADERS, MAX_PICTURE)
    }
}

pub struct Itunes;
impl Source for Itunes {
    fn name(&self) -> &'static str { "itunes" }
    fn search(&self, q: &Query) -> Result<Vec<Hit>, NetError> {
        let term = format!("{} {}", q.title, q.artist);
        let params = [("term", term.trim()), ("media", "music"), ("entity", "song"), ("limit", "15"), ("country", "tw")];
        let body = http_get("https://itunes.apple.com/search", &params, &[])?.ok_or(NetError)?;
        Ok(parse_itunes(&body))
    }
    fn download(&self, url: &str) -> Result<Option<Vec<u8>>, NetError> {
        http_get_bytes(url, &[], MAX_PICTURE)
    }
}

/// The first service with a matching cover: (service, thumbnail). A service that cannot be reached
/// is skipped; only when no service could be reached at all is the answer an error (offline), so the
/// song is tried again later instead of being marked as having no cover.
pub fn lookup(sources: &[&dyn Source], q: &Query) -> Result<Option<(&'static str, Vec<u8>)>, NetError> {
    if q.title.trim().is_empty() {
        return Ok(None);
    }
    let mut answered = false;
    for s in sources {
        let url = match s.search(q) {
            Ok(hits) => { answered = true; choose(&hits, q) }
            Err(_) => continue,
        };
        let Some(url) = url else { continue };
        match s.download(&url) {
            Ok(Some(bytes)) => {
                if let Some(jpg) = crate::cover::thumbnail(&bytes, crate::cover::THUMB_MAX) {
                    return Ok(Some((s.name(), jpg)));
                }
            }
            Ok(None) => {}
            // the search answered but the picture did not come: try again later
            Err(_) => return Err(NetError),
        }
    }
    if answered || sources.is_empty() { Ok(None) } else { Err(NetError) }
}

// ---------- jobs ----------

/// One lookup and the songs it serves.
#[derive(Debug, Clone, PartialEq)]
pub struct Job {
    pub key: String,
    pub query: Query,
    pub ids: Vec<String>,
}

/// Lookups still to do, in library order: songs without a cover whose key was never looked up,
/// or came up empty more than [`RETRY_NONE_SECS`] ago.
pub fn jobs(songs: &[SongRow], done: &HashMap<String, (String, i64)>, now: i64) -> Vec<Job> {
    let mut out: Vec<Job> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for s in songs.iter().filter(|s| s.cover == 0) {
        let Some(key) = song_key(s) else { continue };
        let due = match done.get(&key) {
            None => true,
            Some((st, checked)) => st != "ok" && now - checked > RETRY_NONE_SECS,
        };
        if !due {
            continue;
        }
        match at.get(&key) {
            Some(&i) => out[i].ids.push(s.id.clone()),
            None => {
                at.insert(key.clone(), out.len());
                let query = Query { title: s.title.clone(), artist: s.artist.clone(), album: s.album.clone(), duration: s.duration };
                out.push(Job { key, query, ids: vec![s.id.clone()] });
            }
        }
    }
    out
}

/// Keys no song uses any more (the songs left, or got their own cover or new tags).
pub fn stale_keys(songs: &[SongRow], done: &HashMap<String, (String, i64)>) -> Vec<String> {
    let live: HashSet<String> = songs.iter().filter(|s| s.cover == 0).filter_map(song_key).collect();
    done.keys().filter(|k| !live.contains(*k)).cloned().collect()
}

// ---------- worker ----------

pub struct NetCovers {
    wake: mpsc::Sender<Wake>,
    enabled: AtomicBool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Wake {
    /// the whole library (start, a scan finished, switched on)
    All,
    /// only the song now playing
    Current,
}

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub ids: Vec<String>,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn enabled_in(db: &crate::db::Db) -> bool {
    db.setting(ENABLED_KEY).ok().flatten().map_or(true, |v| v != "false")
}

pub fn init(app: &AppHandle) {
    let state = app.state::<AppState>();
    let enabled = {
        let db = state.db();
        if db.setting(MATCHER_KEY).ok().flatten().as_deref() != Some(MATCHER_VERSION) {
            let _ = db.forget_net_cover_misses();
            let _ = db.set_setting(MATCHER_KEY, MATCHER_VERSION);
        }
        enabled_in(&db)
    };
    let (tx, rx) = mpsc::channel();
    app.manage(NetCovers { wake: tx, enabled: AtomicBool::new(enabled) });
    let h = app.clone();
    if let Err(e) = std::thread::Builder::new().name("linger-netcover".into()).spawn(move || worker(h, rx)) {
        eprintln!("linger: cannot start the cover lookup: {e}");
    }
    wake(app);
}

/// Looks through the whole library (a scan finished, or the app started).
pub fn wake(app: &AppHandle) {
    if let Some(n) = app.try_state::<NetCovers>() {
        let _ = n.wake.send(Wake::All);
    }
}

/// Another song is playing. Never blocks, so it is safe under the player lock.
pub fn notify(app: &AppHandle) {
    if let Some(n) = app.try_state::<NetCovers>() {
        let _ = n.wake.send(Wake::Current);
    }
}

pub fn is_enabled(app: &AppHandle) -> bool {
    app.try_state::<NetCovers>().is_some_and(|n| n.enabled.load(Ordering::SeqCst))
}

pub fn set_enabled(app: &AppHandle, on: bool) -> Result<(), String> {
    app.state::<AppState>().db().set_setting(ENABLED_KEY, if on { "true" } else { "false" }).map_err(|e| e.to_string())?;
    if let Some(n) = app.try_state::<NetCovers>() {
        n.enabled.store(on, Ordering::SeqCst);
        if on {
            let _ = n.wake.send(Wake::All);
        }
    }
    Ok(())
}

fn worker(app: AppHandle, rx: mpsc::Receiver<Wake>) {
    // the song whose lookup last failed for want of a network, not retried on every state change
    let mut current_failed: Option<String> = None;
    let mut offline = false;
    loop {
        let first = if offline {
            match rx.recv_timeout(RETRY_OFFLINE) {
                Ok(w) => w,
                Err(mpsc::RecvTimeoutError::Timeout) => Wake::All,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() { Ok(w) => w, Err(_) => return }
        };
        let mut all = first == Wake::All;
        while let Ok(w) = rx.try_recv() {
            all |= w == Wake::All;
        }
        if !is_enabled(&app) {
            continue;
        }
        if all {
            current_failed = None;
        }
        let stopped = pass(&app, all, &mut current_failed);
        if all {
            offline = stopped;
        }
    }
}

/// The playing song's lookup first, then (for a full pass) the rest of the library.
/// Returns true when it stopped for want of a network.
fn pass(app: &AppHandle, all: bool, current_failed: &mut Option<String>) -> bool {
    let state = app.state::<AppState>();
    let (songs, done) = {
        let db = state.db();
        match (db.all_songs(), db.net_covers()) {
            (Ok(s), Ok(d)) => (s, d),
            _ => return false,
        }
    };
    if all {
        for key in stale_keys(&songs, &done) {
            let _ = std::fs::remove_file(path_of(&state.data_dir, &key));
            let _ = state.db().delete_net_cover(&key);
        }
    }
    let mut todo = jobs(&songs, &done, now());
    let mut errors = 0;
    let netease = Netease;
    let itunes = Itunes;
    let sources: [&dyn Source; 2] = [&netease, &itunes];
    loop {
        if !is_enabled(app) {
            return false;
        }
        while is_enabled(app) && state.scan.is_running() {
            std::thread::sleep(SCAN_WAIT);
        }
        let current = state.player.current_id();
        let pick = current.as_ref().and_then(|id| todo.iter().position(|j| j.ids.contains(id)))
            .filter(|_| current_failed.as_ref() != current.as_ref());
        let i = match (pick, all) {
            (Some(i), _) => i,
            (None, true) if !todo.is_empty() => 0,
            _ => return false,
        };
        let job = todo.remove(i);
        match lookup(&sources, &job.query) {
            Ok(None) => {
                errors = 0;
                let _ = state.db().put_net_cover(&job.key, "none", None, now());
            }
            Ok(Some((source, jpg))) => {
                errors = 0;
                if !store(&state.data_dir, &job.key, &jpg) {
                    eprintln!("linger: cannot save a cover in {}", state.data_dir.join(DIR).display());
                    std::thread::sleep(BETWEEN);
                    continue;
                }
                let _ = state.db().put_net_cover(&job.key, "ok", Some(source), now());
                {
                    let _ = app.emit("covers://found", Found { ids: job.ids.clone() });
                    if current.as_ref().is_some_and(|id| job.ids.contains(id)) {
                        crate::media::notify(app);
                    }
                }
            }
            Err(_) => {
                if current.as_ref().is_some_and(|id| job.ids.contains(id)) {
                    *current_failed = current.clone();
                }
                errors += 1;
                if errors >= MAX_NET_ERRORS {
                    eprintln!("linger: cover lookup paused, the services cannot be reached");
                    return true;
                }
            }
        }
        std::thread::sleep(BETWEEN);
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct CoverSettings {
    pub online: bool,
    /// songs without a cover of their own
    pub missing: usize,
    /// of those, songs with a cover found online
    pub found: usize,
    /// of those, songs looked up with nothing found
    pub none: usize,
}

/// Counts for the settings page.
pub fn counts(songs: &[SongRow], done: &HashMap<String, (String, i64)>) -> (usize, usize, usize) {
    let (mut missing, mut found, mut none) = (0, 0, 0);
    for s in songs.iter().filter(|s| s.cover == 0) {
        missing += 1;
        match song_key(s).and_then(|k| done.get(&k)) {
            Some((st, _)) if st == "ok" => found += 1,
            Some(_) => none += 1,
            None => {}
        }
    }
    (missing, found, none)
}

#[tauri::command(async)]
pub fn cover_settings(app: AppHandle) -> CoverSettings {
    let state = app.state::<AppState>();
    let db = state.db();
    let (missing, found, none) = match (db.all_songs(), db.net_covers()) {
        (Ok(s), Ok(d)) => counts(&s, &d),
        _ => (0, 0, 0),
    };
    CoverSettings { online: is_enabled(&app), missing, found, none }
}

#[tauri::command(async)]
pub fn cover_set_online(online: bool, app: AppHandle) -> Result<(), String> {
    set_enabled(&app, online)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn row(id: &str, title: &str, artist: &str, album: &str, cover: u8) -> SongRow {
        SongRow { added: None, id: id.into(), root_id: 1, file_id: 1, rel: format!("{id}.mp3"), ext: "mp3".into(), codec: "mp3".into(),
            bitrate: 0, size: 1, cover, title: title.into(), artist: artist.into(), album: album.into(), track: 1,
            start_ms: 0, end_ms: None, duration: 269.0, mtime: 1 }
    }
    fn q(title: &str, artist: &str, album: &str, dur: f64) -> Query {
        Query { title: title.into(), artist: artist.into(), album: album.into(), duration: dur }
    }
    fn hit(title: &str, artist: &str, album: &str, dur: f64, url: &str) -> Hit {
        Hit { source: "x".into(), ext_id: url.into(), title: title.into(), artist: artist.into(), album: album.into(), dur, synced: true }
    }

    #[test] fn keys_are_per_album_or_per_song() {
        assert_eq!(key_of("晴天", "周杰伦", "叶惠美"), key_of("晴天 ", "周杰倫", "葉惠美"));
        assert_eq!(key_of("晴天", "周杰伦", "叶惠美"), key_of("东风破", "周杰伦", "叶惠美"));
        assert_ne!(key_of("晴天", "周杰伦", ""), key_of("东风破", "周杰伦", ""));
        assert_eq!(key_of("晴天", "", "叶惠美"), key_of("晴天", "", ""));
        assert_eq!(key_of("", "周杰伦", ""), None);
        assert_eq!(key_of("  ", "", ""), None);
    }
    #[test] fn netease_results_parse_and_pictures_are_safe() {
        let json = r#"{"code":200,"result":{"songs":[
            {"id":1,"name":"晴天","dt":269000,"ar":[{"name":"周杰伦"}],"al":{"name":"叶惠美","picUrl":"http://p2.music.126.net/abc/109951.jpg"}},
            {"id":2,"name":"晴天","dt":269000,"ar":[{"name":"x"}],"al":{"name":"y","picUrl":"https://evil.example.com/a.jpg"}},
            {"id":3,"name":"晴天","dt":269000,"ar":[{"name":"x"}],"al":{"name":"y"}}]}}"#;
        let h = parse_netease(json);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].ext_id, "https://p2.music.126.net/abc/109951.jpg?param=600y600");
        assert_eq!((h[0].title.as_str(), h[0].artist.as_str(), h[0].album.as_str(), h[0].dur), ("晴天", "周杰伦", "叶惠美", 269.0));
        assert!(parse_netease("not json").is_empty());
        assert!(parse_netease(r#"{"code":200,"result":{}}"#).is_empty());
    }
    #[test] fn itunes_results_parse_and_enlarge() {
        let json = r#"{"resultCount":2,"results":[
            {"trackName":"晴天","artistName":"周杰倫","collectionName":"葉惠美","trackTimeMillis":269000,
             "artworkUrl100":"https://is1-ssl.mzstatic.com/image/thumb/Music/v4/aa/100x100bb.jpg"},
            {"trackName":"x","artistName":"y","artworkUrl100":"http://is1.mzstatic.com/a/100x100bb.jpg"}]}"#;
        let h = parse_itunes(json);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].ext_id, "https://is1-ssl.mzstatic.com/image/thumb/Music/v4/aa/600x600bb.jpg");
        assert_eq!(h[0].album, "葉惠美");
    }
    #[test] fn choose_prefers_own_album_and_refuses_doubtful_matches() {
        let hits = vec![
            hit("晴天", "周杰伦", "Live 2004", 270.0, "live"),
            hit("晴天", "周杰伦", "叶惠美", 269.0, "studio"),
            hit("晴天 (翻唱)", "某人", "x", 269.0, "cover"),
        ];
        assert_eq!(choose(&hits, &q("晴天", "周杰伦", "葉惠美", 269.0)).as_deref(), Some("studio"));
        // traditional characters in the result (Taiwan store)
        assert_eq!(choose(&[hit("半島鐵盒", "周杰倫", "八度空間", 317.0, "tw")], &q("半岛铁盒", "周杰伦", "", 318.0)).as_deref(), Some("tw"));
        // no album tag: any matching version
        assert_eq!(choose(&hits, &q("晴天", "周杰伦", "", 270.0)).as_deref(), Some("live"));
        // another artist with the same title and a clearly different length: nothing
        assert_eq!(choose(&[hit("晴天", "别人", "z", 200.0, "no")], &q("晴天", "周杰伦", "", 269.0)), None);
        // different title: nothing
        assert_eq!(choose(&[hit("雨天", "周杰伦", "z", 269.0, "no")], &q("晴天", "周杰伦", "", 269.0)), None);
    }

    struct Fake { name: &'static str, hits: Result<Vec<Hit>, NetError>, pic: Result<Option<Vec<u8>>, NetError>, asked: RefCell<u32> }
    impl Source for Fake {
        fn name(&self) -> &'static str { self.name }
        fn search(&self, _: &Query) -> Result<Vec<Hit>, NetError> { *self.asked.borrow_mut() += 1; self.hits.as_ref().map(|h| h.clone()).map_err(|_| NetError) }
        fn download(&self, _: &str) -> Result<Option<Vec<u8>>, NetError> { self.pic.as_ref().map(|p| p.clone()).map_err(|_| NetError) }
    }
    fn png() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(800, 800, image::Rgb([20, 120, 200]));
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }
    fn fake(name: &'static str, hits: Result<Vec<Hit>, NetError>, pic: Result<Option<Vec<u8>>, NetError>) -> Fake {
        Fake { name, hits, pic, asked: RefCell::new(0) }
    }
    fn good() -> Vec<Hit> { vec![hit("晴天", "周杰伦", "叶惠美", 269.0, "u")] }

    #[test] fn lookup_takes_the_first_service_with_a_match() {
        let a = fake("netease", Ok(good()), Ok(Some(png())));
        let b = fake("itunes", Ok(good()), Ok(Some(png())));
        let (src, jpg) = lookup(&[&a, &b], &q("晴天", "周杰伦", "叶惠美", 269.0)).unwrap().unwrap();
        assert_eq!(src, "netease");
        let img = image::load_from_memory(&jpg).unwrap();
        assert_eq!((img.width(), img.height()), (crate::cover::THUMB_MAX, crate::cover::THUMB_MAX));
        assert_eq!(*b.asked.borrow(), 0);
    }
    #[test] fn lookup_falls_back_and_reports_network_trouble() {
        let q = q("晴天", "周杰伦", "叶惠美", 269.0);
        let down = fake("netease", Err(NetError), Ok(None));
        let none = fake("itunes", Ok(vec![]), Ok(None));
        let ok = fake("itunes", Ok(good()), Ok(Some(png())));
        assert_eq!(lookup(&[&down, &ok], &q).unwrap().unwrap().0, "itunes");
        // one service down but another answered "nothing": that answer stands
        assert_eq!(lookup(&[&down, &none], &q), Ok(None));
        // every service down (offline): try again later rather than record "none"
        let down2 = fake("itunes", Err(NetError), Ok(None));
        assert_eq!(lookup(&[&down, &down2], &q), Err(NetError));
        // found, but the picture did not download: try again later
        let nopic = fake("netease", Ok(good()), Err(NetError));
        assert_eq!(lookup(&[&nopic, &none], &q), Err(NetError));
        let empty = fake("netease", Ok(vec![]), Ok(None));
        assert_eq!(lookup(&[&empty, &none], &q), Ok(None));
        // a picture that is not an image counts as nothing found
        let junk = fake("netease", Ok(good()), Ok(Some(vec![1, 2, 3])));
        assert_eq!(lookup(&[&junk], &q), Ok(None));
        // nothing to search with: nobody is asked
        let watch = fake("netease", Ok(good()), Ok(Some(png())));
        assert_eq!(lookup(&[&watch], &self::q(" ", "周杰伦", "", 1.0)), Ok(None));
        assert_eq!(*watch.asked.borrow(), 0);
    }
    #[test] fn jobs_group_albums_and_skip_songs_with_covers_or_recent_answers() {
        let songs = vec![
            row("1", "晴天", "周杰伦", "叶惠美", 0),
            row("2", "东风破", "周杰伦", "叶惠美", 0),
            row("3", "后来", "刘若英", "", 0),
            row("4", "有封面", "某人", "专辑", 1),
            row("5", "平凡之路", "朴树", "", 0),
            row("6", "", "", "", 0),
        ];
        let now = 100 * 24 * 3600;
        let mut done = HashMap::new();
        done.insert(key_of("后来", "刘若英", "").unwrap(), ("none".to_string(), now - 3600));
        done.insert(key_of("平凡之路", "朴树", "").unwrap(), ("none".to_string(), now - RETRY_NONE_SECS - 1));
        let j = jobs(&songs, &done, now);
        assert_eq!(j.len(), 2);
        assert_eq!(j[0].ids, vec!["1", "2"]);
        assert_eq!(j[0].query, q("晴天", "周杰伦", "叶惠美", 269.0));
        assert_eq!(j[1].ids, vec!["5"]);
        done.insert(key_of("x", "周杰伦", "叶惠美").unwrap(), ("ok".to_string(), 0));
        assert_eq!(jobs(&songs, &done, now).len(), 1);
    }
    #[test] fn counts_for_settings() {
        let songs = vec![row("1", "晴天", "周杰伦", "叶惠美", 0), row("2", "东风破", "周杰伦", "叶惠美", 0),
            row("3", "后来", "刘若英", "", 0), row("4", "x", "y", "", 0), row("5", "z", "y", "", 1)];
        let mut done = HashMap::new();
        done.insert(key_of("晴天", "周杰伦", "叶惠美").unwrap(), ("ok".to_string(), 1));
        done.insert(key_of("后来", "刘若英", "").unwrap(), ("none".to_string(), 1));
        assert_eq!(counts(&songs, &done), (4, 2, 1));
    }
    #[test] fn stale_keys_are_the_unused_ones() {
        let songs = vec![row("1", "晴天", "周杰伦", "叶惠美", 0), row("2", "后来", "刘若英", "", 1)];
        let mut done = HashMap::new();
        for k in [key_of("晴天", "周杰伦", "叶惠美"), key_of("后来", "刘若英", ""), key_of("gone", "x", "")] {
            done.insert(k.unwrap(), ("ok".to_string(), 1));
        }
        let mut s = stale_keys(&songs, &done);
        s.sort();
        let mut want = vec![key_of("后来", "刘若英", "").unwrap(), key_of("gone", "x", "").unwrap()];
        want.sort();
        assert_eq!(s, want);
    }
    #[test] fn stored_pictures_serve_only_songs_without_their_own() {
        let data = tempfile::tempdir().unwrap();
        let s = row("1", "晴天", "周杰伦", "叶惠美", 0);
        assert_eq!(read(data.path(), &s), None);
        assert!(store(data.path(), &song_key(&s).unwrap(), b"jpg"));
        assert_eq!(read(data.path(), &s).as_deref(), Some(&b"jpg"[..]));
        // another song of the same album shares it
        assert_eq!(read(data.path(), &row("2", "东风破", "周杰伦", "叶惠美", 0)).as_deref(), Some(&b"jpg"[..]));
        // a song with its own cover never uses it
        assert_eq!(read(data.path(), &row("3", "晴天", "周杰伦", "叶惠美", 1)), None);
        let left: Vec<_> = std::fs::read_dir(data.path().join(DIR)).unwrap().flatten().collect();
        assert_eq!(left.len(), 1);
    }

    /// Against the real services (needs network): `cargo test live_lookup -- --ignored --nocapture`.
    #[test] #[ignore] fn live_lookup() {
        let songs = [("半岛铁盒", "周杰伦", "", 317.0), ("Baby Blue", "Badfinger", "", 216.0), ("Baby Blue", "", "", 216.0),
            ("Baby Blue", "George Strait", "", 216.0), ("晴天", "周杰伦", "叶惠美", 269.0), ("后来", "刘若英", "", 341.0), ("平凡之路", "朴树", "", 301.0),
            ("稻香", "周杰伦", "", 223.0), ("Hotel California", "Eagles", "", 391.0)];
        let srcs: [&dyn Source; 2] = [&Netease, &Itunes];
        for (t, a, b, d) in songs {
            let query = q(t, a, b, d);
            for s in srcs {
                match s.search(&query) {
                    Err(_) => println!("{t} / {}: search error", s.name()),
                    Ok(hits) => {
                        let first: Vec<String> = hits.iter().take(6).map(|h| format!("{}|{}|{}|{:.0}", h.title, h.artist, h.album, h.dur)).collect();
                        let pick = choose(&hits, &query);
                        let dl = pick.as_deref().map(|u| match s.download(u) {
                            Ok(Some(b)) => format!("{} bytes, thumb {}", b.len(), crate::cover::thumbnail(&b, 360).is_some()),
                            Ok(None) => "404/too big".into(),
                            Err(_) => "download error".into(),
                        });
                        println!("{t} / {}: {} hits {first:?} pick={pick:?} dl={dl:?}", s.name(), hits.len());
                    }
                }
            }
            println!("{t}: lookup = {:?}", lookup(&srcs, &query).map(|o| o.map(|(s, j)| (s, j.len()))));
        }
    }
}
