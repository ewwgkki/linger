//! Covers picked by hand: the user searches NetEase and the iTunes Store for a song (or album) and
//! picks a picture. It wins over the song's own cover and over one found automatically. Pictures are
//! kept in Linger's data folder (`mancovers/`), shared by the songs that use them; music files are
//! never written. Taking the pick back shows the song's own cover again.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::lyrics::online::Query;
use crate::netcover::{itunes_picture, netease_picture, Hit, Itunes, Netease, Source};
use crate::state::AppState;

const DIR: &str = "mancovers";
/// Results shown at most (both services together).
const MAX_RESULTS: usize = 16;
/// Small pictures for the result grid.
const PREVIEW: u32 = 200;

// ---------- files ----------

pub fn path_of(data_dir: &Path, file: &str) -> PathBuf {
    data_dir.join(DIR).join(file)
}

/// File names are made by Linger (hex + .jpg); anything else in the database is not trusted.
fn safe_name(file: &str) -> bool {
    file.strip_suffix(".jpg").is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The hand-picked cover file of a song, if it has one.
pub fn path_for(state: &AppState, id: &str) -> Option<PathBuf> {
    let (file, _) = state.db().manual_cover(id).ok().flatten()?;
    safe_name(&file).then(|| path_of(&state.data_dir, &file)).filter(|p| p.is_file())
}

pub fn read(state: &AppState, id: &str) -> Option<Vec<u8>> {
    std::fs::read(path_for(state, id)?).ok()
}

fn name_for(jpg: &[u8]) -> String {
    let mut h = sha1_smol::Sha1::new();
    h.update(jpg);
    format!("{}.jpg", &h.digest().to_string()[..16])
}

fn store(data_dir: &Path, jpg: &[u8]) -> Option<String> {
    let dir = data_dir.join(DIR);
    std::fs::create_dir_all(&dir).ok()?;
    let name = name_for(jpg);
    let dest = dir.join(&name);
    if dest.is_file() {
        return Some(name);
    }
    let tmp = dest.with_extension(format!("{}.tmp", std::process::id()));
    if std::fs::write(&tmp, jpg).is_err() || std::fs::rename(&tmp, &dest).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    Some(name)
}

/// Removes pictures no song uses any more.
fn prune(data_dir: &Path, used: &HashSet<String>) {
    let Ok(rd) = std::fs::read_dir(data_dir.join(DIR)) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if safe_name(&name) && !used.contains(&name) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn prune_with_db(state: &AppState) {
    if let Ok(all) = state.db().manual_covers() {
        let used: HashSet<String> = all.into_values().map(|(f, _)| f).collect();
        prune(&state.data_dir, &used);
    }
}

// ---------- search ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CoverHit {
    pub source: String,
    /// the full-size picture (what `cover_choose` downloads)
    pub url: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// small picture as a data: URL (the page may not load pictures from the internet itself)
    pub preview: String,
}

/// The address of a smaller copy of a result's picture.
pub fn preview_url(source: &str, url: &str) -> Option<String> {
    match source {
        "netease" => Some(format!("{}?param={PREVIEW}y{PREVIEW}", url.split('?').next()?)),
        "itunes" => Some(url.replace("/600x600bb.", &format!("/{PREVIEW}x{PREVIEW}bb."))),
        _ => None,
    }
}

/// Results of both services, one per picture: an equal share from each (so neither crowds the other
/// out), NetEase's first, then the rest of either if one had fewer.
pub fn merge(lists: Vec<Vec<Hit>>) -> Vec<Hit> {
    let mut seen = HashSet::new();
    let lists: Vec<Vec<Hit>> = lists.into_iter().map(|l| l.into_iter().filter(|h| seen.insert(h.ext_id.clone())).collect()).collect();
    let share = MAX_RESULTS / lists.len().max(1);
    let mut out: Vec<Hit> = Vec::new();
    let mut rest: Vec<Hit> = Vec::new();
    for l in lists {
        let mut it = l.into_iter();
        out.extend(it.by_ref().take(share));
        rest.extend(it);
    }
    let room = MAX_RESULTS.saturating_sub(out.len());
    out.extend(rest.into_iter().take(room));
    out
}

/// Is `url` a picture address one of the services gave (nothing else is ever downloaded)?
pub fn trusted(source: &str, url: &str) -> bool {
    match source {
        "netease" => netease_picture(url).as_deref() == Some(url),
        "itunes" => itunes_picture(url).as_deref() == Some(url) && url.contains("/600x600bb."),
        _ => false,
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn source_of(name: &str) -> Option<&'static dyn Source> {
    match name {
        "netease" => Some(&Netease),
        "itunes" => Some(&Itunes),
        _ => None,
    }
}

fn search(title: &str, artist: &str) -> Result<Vec<CoverHit>, String> {
    let q = Query { title: title.trim().into(), artist: artist.trim().into(), album: String::new(), duration: 0.0 };
    if q.title.is_empty() && q.artist.is_empty() {
        return Ok(Vec::new());
    }
    let (ne, it) = std::thread::scope(|s| {
        let a = s.spawn(|| Netease.search(&q));
        let b = s.spawn(|| Itunes.search(&q));
        (a.join().unwrap_or(Err(crate::lyrics::online::NetError)), b.join().unwrap_or(Err(crate::lyrics::online::NetError)))
    });
    if ne.is_err() && it.is_err() {
        return Err("cover.netError".into());
    }
    let hits = merge(vec![ne.unwrap_or_default(), it.unwrap_or_default()]);
    // the small pictures, all at once
    let previews: Vec<Option<String>> = std::thread::scope(|s| {
        let jobs: Vec<_> = hits.iter().map(|h| s.spawn(move || {
            let src = source_of(&h.source)?;
            let bytes = src.download(&preview_url(&h.source, &h.ext_id)?).ok()??;
            let jpg = crate::cover::thumbnail(&bytes, PREVIEW)?;
            Some(format!("data:image/jpeg;base64,{}", base64(&jpg)))
        })).collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    Ok(hits.into_iter().zip(previews).filter_map(|(h, p)| Some(CoverHit {
        source: h.source, url: h.ext_id, title: h.title, artist: h.artist, album: h.album, preview: p?,
    })).collect())
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn changed(app: &AppHandle, ids: &[String]) {
    let state = app.state::<AppState>();
    if state.player.current_id().is_some_and(|id| ids.contains(&id)) {
        crate::media::notify(app);
    }
}

// ---------- commands ----------

#[tauri::command]
pub async fn cover_search(title: String, artist: String) -> Result<Vec<CoverHit>, String> {
    tauri::async_runtime::spawn_blocking(move || search(&title, &artist)).await.map_err(|e| e.to_string())?
}

/// Downloads the picked picture and gives it to `ids`. Returns how many songs got it.
#[tauri::command]
pub async fn cover_choose(ids: Vec<String>, source: String, url: String, app: AppHandle) -> Result<usize, String> {
    if ids.is_empty() {
        return Ok(0);
    }
    if !trusted(&source, &url) {
        return Err("cover.netError".into());
    }
    let a = app.clone();
    let list = ids.clone();
    let n = tauri::async_runtime::spawn_blocking(move || -> Result<usize, String> {
        let ids = list;
        let state = a.state::<AppState>();
        let src = source_of(&source).ok_or("cover.netError")?;
        let bytes = src.download(&url).map_err(|_| "cover.netError")?.ok_or("cover.netError")?;
        let jpg = crate::cover::thumbnail(&bytes, crate::cover::THUMB_MAX).ok_or("cover.netError")?;
        let file = store(&state.data_dir, &jpg).ok_or("cover.saveError")?;
        state.db().put_manual_covers(&ids, &file, &source, now()).map_err(|e| e.to_string())?;
        prune_with_db(&state);
        Ok(ids.len())
    }).await.map_err(|e| e.to_string())??;
    changed(&app, &ids);
    Ok(n)
}

/// Takes hand-picked covers back: the songs show their own (or none) again.
#[tauri::command]
pub async fn cover_reset(ids: Vec<String>, app: AppHandle) -> Result<usize, String> {
    let a = app.clone();
    let list = ids.clone();
    let n = tauri::async_runtime::spawn_blocking(move || -> Result<usize, String> {
        let state = a.state::<AppState>();
        let n = state.db().delete_manual_covers(&list).map_err(|e| e.to_string())?;
        prune_with_db(&state);
        Ok(n)
    }).await.map_err(|e| e.to_string())??;
    changed(&app, &ids);
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(src: &str, url: &str) -> Hit {
        Hit { source: src.into(), ext_id: url.into(), title: "t".into(), artist: "a".into(), album: "b".into(), dur: 0.0, synced: true }
    }

    #[test] fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0x00]), "//4A");
    }

    #[test] fn only_service_pictures_are_downloaded() {
        let ne = "https://p1.music.126.net/abc/123.jpg?param=600y600";
        let it = "https://is1-ssl.mzstatic.com/image/thumb/x/600x600bb.jpg";
        assert!(trusted("netease", ne));
        assert!(trusted("itunes", it));
        assert!(!trusted("netease", "https://evil.example/123.jpg?param=600y600"));
        assert!(!trusted("netease", "http://p1.music.126.net/abc/123.jpg?param=600y600"));
        assert!(!trusted("itunes", "https://evil.example/600x600bb.jpg"));
        assert!(!trusted("itunes", ne));
        assert!(!trusted("file", "/etc/passwd"));
    }

    #[test] fn previews_are_small_copies() {
        assert_eq!(preview_url("netease", "https://p1.music.126.net/a/1.jpg?param=600y600").unwrap(), "https://p1.music.126.net/a/1.jpg?param=200y200");
        assert_eq!(preview_url("itunes", "https://is1-ssl.mzstatic.com/i/600x600bb.jpg").unwrap(), "https://is1-ssl.mzstatic.com/i/200x200bb.jpg");
        assert_eq!(preview_url("x", "u"), None);
    }

    #[test] fn results_merge_one_per_picture() {
        let m = merge(vec![vec![hit("netease", "1"), hit("netease", "2"), hit("netease", "1")], vec![hit("itunes", "3"), hit("itunes", "2")]]);
        assert_eq!(m.iter().map(|h| h.ext_id.as_str()).collect::<Vec<_>>(), ["1", "2", "3"]);
        let many: Vec<Hit> = (0..40).map(|i| hit("netease", &i.to_string())).collect();
        assert_eq!(merge(vec![many.clone()]).len(), MAX_RESULTS);
        // a long NetEase list leaves room for iTunes
        let it: Vec<Hit> = (100..110).map(|i| hit("itunes", &i.to_string())).collect();
        let m = merge(vec![many.clone(), it]);
        assert_eq!((m.len(), m.iter().filter(|h| h.source == "itunes").count()), (MAX_RESULTS, MAX_RESULTS / 2));
        // and a short one gives its unused share to the other
        let m = merge(vec![many, vec![hit("itunes", "x")]]);
        assert_eq!((m.len(), m.last().unwrap().source.as_str()), (MAX_RESULTS, "netease"));
    }

    /// `cargo test --lib live_cover_search -- --ignored --nocapture` (needs the internet).
    #[test] #[ignore] fn live_cover_search() {
        for (t, a) in [("叶惠美", "周杰伦"), ("半岛铁盒", "周杰伦"), ("Hotel California", "Eagles"), ("后来", "")] {
            let r = search(t, a).unwrap();
            println!("{t} / {a}: {} results", r.len());
            for h in &r {
                println!("  {} | {} | {} | {} | preview {} bytes | trusted {}", h.source, h.album, h.artist, h.url, h.preview.len(), trusted(&h.source, &h.url));
            }
            assert!(!r.is_empty(), "{t}: nothing");
            assert!(r.iter().all(|h| trusted(&h.source, &h.url) && h.preview.starts_with("data:image/jpeg;base64,")));
            let h = &r[0];
            let bytes = source_of(&h.source).unwrap().download(&h.url).unwrap().unwrap();
            assert!(crate::cover::thumbnail(&bytes, crate::cover::THUMB_MAX).is_some());
        }
    }

    #[test] fn files_are_shared_and_pruned() {
        let dir = std::env::temp_dir().join(format!("linger-mancover-{}", std::process::id()));
        let a = store(&dir, b"one").unwrap();
        assert_eq!(store(&dir, b"one").unwrap(), a);
        let b = store(&dir, b"two").unwrap();
        assert!(safe_name(&a) && safe_name(&b) && !safe_name("../x.jpg") && !safe_name(".jpg"));
        prune(&dir, &HashSet::from([b.clone()]));
        assert!(!path_of(&dir, &a).exists());
        assert!(path_of(&dir, &b).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
