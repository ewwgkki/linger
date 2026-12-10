//! Tidying file names: "Title - Artist.ext" from the names Linger shows. This is the one place
//! Linger writes to a music folder, and only after the user confirms the preview. Only the file
//! name changes (and a same-named `.lrc` beside it); every batch is logged so it can be undone.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::db::{Db, RenameSource};
use crate::state::AppState;

/// Longest file name stem written.
const MAX_STEM: usize = 150;

/// Why a song is not renamed.
pub const SAME: &str = "rename.same";
pub const EMPTY: &str = "rename.empty";
pub const SHARED: &str = "rename.shared";
pub const TAKEN: &str = "rename.taken";
const FAILED: &str = "rename.failed";
const MISSING: &str = "rename.missing";
const NO_UNDO: &str = "rename.noUndo";

/// A name part made safe for Windows and macOS file names.
fn clean(part: &str) -> String {
    let s: String = part
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '/' | '\\' => '&',
            ':' => '：',
            '*' => '＊',
            '?' => '？',
            '"' => '＂',
            '<' => '＜',
            '>' => '＞',
            '|' => '｜',
            c => c,
        })
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "Title - Artist.ext", or None when either name is empty.
pub fn new_name(title: &str, artist: &str, ext: &str) -> Option<String> {
    let (t, a) = (clean(title), clean(artist));
    if t.is_empty() || a.is_empty() {
        return None;
    }
    Some(finish(format!("{t} - {a}"), ext))
}

/// A file name the user typed (without extension, though a typed matching one is dropped),
/// made safe the same way; None when nothing is left.
pub fn custom_name(typed: &str, ext: &str) -> Option<String> {
    let mut s = clean(typed);
    if !ext.is_empty() && s.to_lowercase().ends_with(&format!(".{}", ext.to_lowercase())) {
        s.truncate(s.len() - ext.len() - 1);
    }
    let s = s.trim().trim_end_matches([' ', '.']).trim_start_matches('.').trim().to_string();
    if s.is_empty() {
        return None;
    }
    Some(finish(s, ext))
}

fn finish(stem: String, ext: &str) -> String {
    let mut stem = stem;
    if stem.chars().count() > MAX_STEM {
        stem = stem.chars().take(MAX_STEM).collect();
    }
    let stem = stem.trim_end_matches([' ', '.']).to_string();
    if ext.is_empty() { stem } else { format!("{stem}.{ext}") }
}

fn split_rel(rel: &str) -> (&str, &str) {
    rel.rsplit_once('/').unwrap_or(("", rel))
}

fn ext_of(file: &str) -> &str {
    file.rsplit_once('.').map_or("", |(_, e)| e)
}

fn join_rel(dir: &str, file: &str) -> String {
    if dir.is_empty() { file.to_string() } else { format!("{dir}/{file}") }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlanRow {
    pub id: String,
    pub old: String,
    pub new: String,
    /// None: will be renamed; otherwise the reason it is not
    pub skip: Option<&'static str>,
    /// the new name was typed by the user
    pub custom: bool,
    /// the file's extension, which a typed name keeps
    pub ext: String,
}

/// What a rename would do for each song. `custom` holds names the user typed, by song id;
/// `taken(root, rel)` tells whether another file already uses a name.
pub fn plan(sources: &[RenameSource], custom: &HashMap<String, String>, taken: &dyn Fn(i64, &str) -> bool) -> Vec<PlanRow> {
    let mut claimed: HashSet<(i64, String)> = HashSet::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut rows = Vec::new();
    for s in sources {
        if !seen.insert(s.song_id.clone()) {
            continue;
        }
        let (dir, file) = split_rel(&s.rel);
        let typed = custom.get(&s.song_id);
        let target = match typed {
            Some(t) => custom_name(t, ext_of(file)),
            None => new_name(&s.title, &s.artist, ext_of(file)),
        };
        let new = target.as_deref().map(|f| join_rel(dir, f)).unwrap_or_default();
        let skip = if s.shared {
            Some(SHARED)
        } else if target.is_none() {
            Some(EMPTY)
        } else if new == s.rel {
            Some(SAME)
        } else if (new.to_lowercase() != s.rel.to_lowercase() && taken(s.root_id, &new))
            || !claimed.insert((s.root_id, new.to_lowercase()))
        {
            Some(TAKEN)
        } else {
            None
        };
        rows.push(PlanRow { id: s.song_id.clone(), old: file.to_string(), new: target.unwrap_or_default(), skip,
            custom: typed.is_some(), ext: ext_of(file).to_string() });
    }
    rows
}

fn abs(root: &str, rel: &str) -> PathBuf {
    rel.split('/').filter(|p| !p.is_empty()).fold(PathBuf::from(root), |acc, p| acc.join(p))
}

/// The `.lrc` beside `audio` with the same stem (any letter case of the extension).
fn sibling_lrc(audio: &Path) -> Option<PathBuf> {
    let stem = audio.file_stem()?.to_os_string();
    std::fs::read_dir(audio.parent()?).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.file_stem() == Some(stem.as_os_str()) && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lrc"))
    })
}

/// Renames `from` to `to`, also when only the letter case differs (Windows and macOS ignore case).
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    let same_but_case = from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase();
    if same_but_case {
        let tmp = from.with_file_name(format!(".linger-rename-{}", std::process::id()));
        std::fs::rename(from, &tmp)?;
        return std::fs::rename(&tmp, to).or_else(|e| {
            let _ = std::fs::rename(&tmp, from);
            Err(e)
        });
    }
    if to.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "target exists"));
    }
    std::fs::rename(from, to)
}

/// One renamed file, as logged for undo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Done {
    pub root_id: i64,
    pub old_rel: String,
    pub new_rel: String,
    /// the `.lrc` beside it: (old file name, new file name)
    #[serde(default)]
    pub lrc: Option<(String, String)>,
    /// names pinned for an untagged song: (title, artist)
    #[serde(default)]
    pub pin: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    pub created: i64,
    pub items: Vec<Done>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Failed {
    pub old: String,
    pub reason: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Outcome {
    pub renamed: usize,
    pub failed: Vec<Failed>,
    /// (old song id, new song id) for the play queue
    #[serde(skip)]
    pub moved: Vec<(String, String)>,
}

/// Renames the songs `ids` whose plan row has no skip reason, to the names typed in `custom` where
/// there is one. Each file is handled on its own.
pub fn apply(db: &mut Db, ids: &[String], custom: &HashMap<String, String>) -> (Outcome, Batch) {
    let mut seen = HashSet::new();
    let sources: Vec<RenameSource> = db.rename_sources(Some(ids), None).unwrap_or_default()
        .into_iter().filter(|s| seen.insert(s.song_id.clone())).collect();
    let rows = plan(&sources, custom, &|root, rel| db.file_taken(root, rel).unwrap_or(true));
    let mut out = Outcome::default();
    let mut batch = Batch { created: now(), items: Vec::new() };
    for (s, row) in sources.iter().zip(rows) {
        if row.skip.is_some() {
            continue;
        }
        let (dir, _) = split_rel(&s.rel);
        let new_rel = join_rel(dir, &row.new);
        let (from, to) = (abs(&s.root_path, &s.rel), abs(&s.root_path, &new_rel));
        if !from.is_file() {
            out.failed.push(Failed { old: row.old, reason: MISSING });
            continue;
        }
        let lrc = sibling_lrc(&from);
        if let Err(e) = move_file(&from, &to) {
            eprintln!("linger: rename: {e}");
            out.failed.push(Failed { old: row.old, reason: FAILED });
            continue;
        }
        // the lyrics file follows when its new name is free
        let lrc_done = lrc.and_then(|old| {
            let new = to.with_extension(old.extension()?);
            if new.exists() || std::fs::rename(&old, &new).is_err() {
                return None;
            }
            Some((old.file_name()?.to_string_lossy().into_owned(), new.file_name()?.to_string_lossy().into_owned()))
        });
        // a typed name is the user's word on the song, so an untagged song reads its names from it
        let pin = (!s.tagged && !row.custom).then(|| (s.title.clone(), s.artist.clone()));
        match db.follow_rename(s.root_id, &s.root_path, &s.rel, &new_rel, pin.as_ref().map(|(t, a)| (t.as_str(), a.as_str()))) {
            Ok(Some(ids)) => out.moved.push(ids),
            other => eprintln!("linger: rename: the library did not follow {}: {other:?}", s.rel),
        }
        out.renamed += 1;
        batch.items.push(Done { root_id: s.root_id, old_rel: s.rel.clone(), new_rel, lrc: lrc_done, pin });
    }
    if batch.items.iter().any(|d| d.pin.is_none()) {
        // the names shown follow the new file names where the tags leave it to them
        if let Err(e) = db.apply_names() {
            eprintln!("linger: rename: names: {e}");
        }
    }
    (out, batch)
}

/// Puts a batch back. Files renamed since then, or missing, are skipped and reported.
pub fn undo(db: &mut Db, batch: &Batch) -> Outcome {
    let roots = db.roots().unwrap_or_default();
    let mut out = Outcome::default();
    for d in batch.items.iter().rev() {
        let Some(root) = roots.iter().find(|r| r.id == d.root_id) else {
            out.failed.push(Failed { old: d.new_rel.clone(), reason: MISSING });
            continue;
        };
        let (from, to) = (abs(&root.path, &d.new_rel), abs(&root.path, &d.old_rel));
        if !from.is_file() || move_file(&from, &to).is_err() {
            out.failed.push(Failed { old: d.new_rel.clone(), reason: FAILED });
            continue;
        }
        if let Some((old, new)) = &d.lrc {
            let _ = std::fs::rename(to.with_file_name(new), to.with_file_name(old));
        }
        if let Ok(Some((cur, prev))) = db.follow_rename(d.root_id, &root.path, &d.new_rel, &d.old_rel, None) {
            if let Some((t, a)) = &d.pin {
                let _ = db.unpin_name(&prev, t, a);
            }
            out.moved.push((cur, prev));
        }
        out.renamed += 1;
    }
    if out.renamed > 0 {
        if let Err(e) = db.apply_names() {
            eprintln!("linger: rename undo: names: {e}");
        }
    }
    out
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn log_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("renames")
}

/// The newest logged batch and its file.
fn last_batch(data_dir: &Path) -> Option<(PathBuf, Batch)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(log_dir(data_dir)).ok()?.flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    let path = files.pop()?;
    let batch = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    Some((path, batch))
}

fn save_batch(data_dir: &Path, batch: &Batch) {
    let dir = log_dir(data_dir);
    let path = dir.join(format!("{:012}.json", batch.created));
    let result = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, serde_json::to_vec_pretty(batch).unwrap_or_default()));
    if let Err(e) = result {
        eprintln!("linger: cannot log the rename: {e}");
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LastRename {
    pub created: i64,
    pub count: usize,
}

fn changed(app: &AppHandle, out: &Outcome) {
    crate::commands::player::follow_renames(app, &out.moved);
    let _ = app.emit("playlists://changed", crate::commands::playlists::PlaylistsChanged { id: None, favorites: true });
}

/// The preview: the songs `ids`, or every song in folder `root`.
#[tauri::command(async)]
pub fn rename_preview(ids: Option<Vec<String>>, root: Option<i64>, names: Option<HashMap<String, String>>, state: State<'_, AppState>) -> Result<Vec<PlanRow>, String> {
    let db = state.db();
    let sources = db.rename_sources(ids.as_deref(), root).map_err(|e| e.to_string())?;
    Ok(plan(&sources, &names.unwrap_or_default(), &|r, rel| db.file_taken(r, rel).unwrap_or(true)))
}

/// Renames the confirmed songs and logs the batch for undo.
#[tauri::command(async)]
pub fn rename_apply(ids: Vec<String>, names: Option<HashMap<String, String>>, app: AppHandle, state: State<'_, AppState>) -> Outcome {
    let (out, batch) = apply(&mut state.db(), &ids, &names.unwrap_or_default());
    if !batch.items.is_empty() {
        save_batch(&state.data_dir, &batch);
    }
    changed(&app, &out);
    out
}

#[tauri::command(async)]
pub fn rename_last(state: State<'_, AppState>) -> Option<LastRename> {
    last_batch(&state.data_dir).map(|(_, b)| LastRename { created: b.created, count: b.items.len() })
}

/// Undoes the newest batch; its log is removed so the one before becomes the last.
#[tauri::command(async)]
pub fn rename_undo(app: AppHandle, state: State<'_, AppState>) -> Result<Outcome, String> {
    let (path, batch) = last_batch(&state.data_dir).ok_or(NO_UNDO)?;
    let out = undo(&mut state.db(), &batch);
    if let Err(e) = std::fs::remove_file(&path) {
        eprintln!("linger: rename log: {e}");
    }
    changed(&app, &out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{song_id, FileMeta, NewSong};

    fn src(id: &str, title: &str, artist: &str, rel: &str) -> RenameSource {
        RenameSource { song_id: id.into(), title: title.into(), artist: artist.into(), root_id: 1, root_path: "R".into(),
            rel: rel.into(), shared: false, tagged: true }
    }

    #[test]
    fn names_are_title_then_artist_and_safe() {
        assert_eq!(new_name("See You Again", "Wiz Khalifa&Charlie Puth", "mp3").as_deref(), Some("See You Again - Wiz Khalifa&Charlie Puth.mp3"));
        assert_eq!(new_name("I See the Light", "Mandy Moore/Zachary Levi", "MP3").as_deref(), Some("I See the Light - Mandy Moore&Zachary Levi.MP3"));
        assert_eq!(new_name("Why?", "A: B", "flac").as_deref(), Some("Why？ - A： B.flac"));
        assert_eq!(new_name("  a  b ", "c.", "m4a").as_deref(), Some("a b - c.m4a"));
        assert_eq!(new_name("", "x", "mp3"), None);
        assert_eq!(new_name("x", " ", "mp3"), None);
        let long = new_name(&"字".repeat(200), "A", "mp3").unwrap();
        assert_eq!(long.chars().count(), MAX_STEM + 4);
    }

    #[test]
    fn the_preview_says_why_a_song_stays() {
        let mut cue = src("c", "Live", "Band", "d/Live.flac");
        cue.shared = true;
        let sources = vec![
            src("a", "See You Again", "Wiz Khalifa", "New/Wiz Khalifa - See You Again.mp3"),
            src("b", "Shutterbug", "Glenna", "New/Shutterbug - Glenna.mp3"),
            src("e", "", "Glenna", "New/x.mp3"),
            cue,
            src("t", "Taken", "Me", "New/old.mp3"),
            src("d1", "Same", "Song", "New/1.mp3"),
            src("d2", "Same", "Song", "New/2.mp3"),
            src("k", "Case", "Only", "New/case - only.mp3"),
        ];
        let taken = |_: i64, rel: &str| rel == "New/Taken - Me.mp3" || rel.eq_ignore_ascii_case("New/Case - Only.mp3");
        let rows = plan(&sources, &HashMap::new(), &taken);
        let skips: Vec<Option<&str>> = rows.iter().map(|r| r.skip).collect();
        assert_eq!(skips, vec![None, Some(SAME), Some(EMPTY), Some(SHARED), Some(TAKEN), None, Some(TAKEN), None]);
        assert_eq!(rows[0].new, "See You Again - Wiz Khalifa.mp3");
        assert_eq!(rows[0].old, "Wiz Khalifa - See You Again.mp3");
    }

    /// A library with one untagged song (in a playlist, liked, with lyrics) and its file on disk.
    fn setup() -> (tempfile::TempDir, Db, String) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy().replace('\\', "/");
        std::fs::create_dir_all(dir.path().join("New")).unwrap();
        std::fs::write(dir.path().join("New/Wiz Khalifa - See You Again.mp3"), b"audio").unwrap();
        std::fs::write(dir.path().join("New/Wiz Khalifa - See You Again.lrc"), b"[00:01]x").unwrap();
        let mut db = Db::open_in_memory().unwrap();
        let r = db.add_root(&root).unwrap();
        let rel = "New/Wiz Khalifa - See You Again.mp3";
        let m = FileMeta { tag_title: String::new(), tag_artist: String::new(), rel: rel.into(), ext: "mp3".into(), size: 5, mtime: 1,
            codec: "mp3".into(), bitrate: 320, duration: 230.0, cover: 0, cue_sig: None };
        let id = song_id(&root, rel, 0);
        db.replace_file(r.id, &m, &[NewSong { id: id.clone(), title: "See You Again".into(), artist: "Wiz Khalifa".into(),
            album: String::new(), track: 0, start_ms: 0, end_ms: None, duration: 230.0 }]).unwrap();
        let p = db.create_playlist("Mix", 1).unwrap();
        db.playlist_add(p, &[id.clone()], 1).unwrap();
        db.set_favorites(&[id.clone()], true, 1).unwrap();
        (dir, db, id)
    }

    #[test]
    fn renaming_moves_the_file_its_lyrics_and_everything_linked() {
        let (dir, mut db, id) = setup();
        let (out, batch) = apply(&mut db, &[id.clone()], &HashMap::new());
        assert_eq!((out.renamed, out.failed.len()), (1, 0));
        let new_file = dir.path().join("New/See You Again - Wiz Khalifa.mp3");
        assert!(new_file.is_file() && !dir.path().join("New/Wiz Khalifa - See You Again.mp3").exists());
        assert!(dir.path().join("New/See You Again - Wiz Khalifa.lrc").is_file());
        let (old, new) = &out.moved[0];
        assert_eq!(old, &id);
        let song = db.song(new).unwrap().unwrap();
        assert_eq!((song.title.as_str(), song.artist.as_str()), ("See You Again", "Wiz Khalifa"));
        assert_eq!(db.playlist_items(db.playlists().unwrap()[0].id).unwrap()[0].song_id, *new);
        assert_eq!(db.favorites().unwrap()[0].song_id, *new);
        // the shown names stay through the next name pass, even though the file has no tags
        db.apply_names().unwrap();
        let song = db.song(new).unwrap().unwrap();
        assert_eq!((song.title.as_str(), song.artist.as_str()), ("See You Again", "Wiz Khalifa"));
        assert_eq!(batch.items.len(), 1);

        let back = undo(&mut db, &batch);
        assert_eq!((back.renamed, back.failed.len()), (1, 0));
        assert!(dir.path().join("New/Wiz Khalifa - See You Again.mp3").is_file());
        assert!(dir.path().join("New/Wiz Khalifa - See You Again.lrc").is_file());
        assert!(db.song(&id).unwrap().is_some());
        assert_eq!(db.favorites().unwrap()[0].song_id, id);
    }

    #[test]
    fn a_name_taken_on_disk_is_not_overwritten() {
        let (dir, mut db, id) = setup();
        std::fs::write(dir.path().join("New/See You Again - Wiz Khalifa.mp3"), b"other").unwrap();
        let (out, batch) = apply(&mut db, &[id.clone()], &HashMap::new());
        assert_eq!((out.renamed, out.failed.len()), (0, 1));
        assert!(batch.items.is_empty());
        assert_eq!(std::fs::read(dir.path().join("New/See You Again - Wiz Khalifa.mp3")).unwrap(), b"other");
        assert!(db.song(&id).unwrap().is_some());
    }

    #[test]
    fn a_typed_name_is_cleaned_and_checked_like_the_suggestion() {
        assert_eq!(custom_name("She - Elvis Costello", "mp3").as_deref(), Some("She - Elvis Costello.mp3"));
        assert_eq!(custom_name("  She: live.MP3 ", "mp3").as_deref(), Some("She： live.mp3"));
        assert_eq!(custom_name(" .. ", "mp3"), None);
        let sources = vec![
            src("a", "電影主題曲-新娘百分百-She 1", "016英文抒情老歌", "K/x.mp3"),
            src("b", "Same", "Song", "K/Same - Song.mp3"),
            src("c", "C", "D", "K/c.mp3"),
            src("d", "E", "F", "K/d.mp3"),
        ];
        let custom: HashMap<String, String> = [("a", "She - Elvis Costello"), ("b", "Same - Song (Live)"), ("c", "  "), ("d", "Taken")]
            .into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let rows = plan(&sources, &custom, &|_, rel| rel == "K/Taken.mp3");
        assert_eq!(rows[0].new, "She - Elvis Costello.mp3");
        assert!(rows[0].custom && rows[0].skip.is_none());
        assert_eq!((rows[1].new.as_str(), rows[1].skip), ("Same - Song (Live).mp3", None));
        assert_eq!(rows[2].skip, Some(EMPTY));
        assert_eq!(rows[3].skip, Some(TAKEN));
    }

    #[test]
    fn a_typed_name_renames_and_an_untagged_song_follows_it() {
        let (dir, mut db, id) = setup();
        let custom: HashMap<String, String> = [(id.clone(), "See You Again (Live) - Wiz Khalifa".to_string())].into_iter().collect();
        let (out, batch) = apply(&mut db, &[id.clone()], &custom);
        assert_eq!((out.renamed, out.failed.len()), (1, 0));
        assert!(dir.path().join("New/See You Again (Live) - Wiz Khalifa.mp3").is_file());
        assert!(dir.path().join("New/See You Again (Live) - Wiz Khalifa.lrc").is_file());
        let song = db.song(&out.moved[0].1).unwrap().unwrap();
        assert_eq!((song.title.as_str(), song.artist.as_str()), ("See You Again (Live)", "Wiz Khalifa"));
        let back = undo(&mut db, &batch);
        assert_eq!(back.renamed, 1);
        assert!(dir.path().join("New/Wiz Khalifa - See You Again.mp3").is_file());
    }
}
