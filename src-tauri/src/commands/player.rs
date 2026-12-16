//! Player commands and events. The queue lives here (not in the webview) so media keys and
//! the tray (P4) drive the same state.
//!
//! Events: "player://state" PlayerStateDto, "player://pos" { pos }, "player://error" { id, reason },
//! "library://online" Vec<RootDto> (a folder found unreachable while playing).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::db::{Db, Root, SongRow};
use crate::player::decode::DecodeError;
use crate::player::engine::{Engine, EngineEvent};
use crate::player::queue::{Part, Queue, QueueSnapshot, Repeat};
use crate::resume::{start_pos, SavedPos};
use crate::state::AppState;

const SKIP_DELAY: Duration = Duration::from_millis(1200);
/// Consecutive failures after which error-skipping gives up.
const MAX_FAILURES: usize = 3;
/// Same cap as the scan's folder probe.
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
/// `prev` past this point restarts the song instead
const PREV_RESTART_SECS: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorAction {
    Stop,
    SkipAfter(Duration),
}

/// `failures`: consecutive failures including this one. Stops after 3 in a row (or once every
/// song of a shorter queue failed), so a dropped NAS does not skip through a 900-song queue.
pub fn on_error(failures: usize, queue_len: usize) -> ErrorAction {
    if failures >= MAX_FAILURES.min(queue_len) {
        ErrorAction::Stop
    } else {
        ErrorAction::SkipAfter(SKIP_DELAY)
    }
}

/// i18n key for a playback failure.
pub fn error_reason(e: &DecodeError) -> &'static str {
    match e {
        DecodeError::NotFound => "player.notFound",
        DecodeError::NeedFfmpeg => "player.needFfmpeg",
        DecodeError::Unsupported => "player.unsupported",
        DecodeError::Io(_) => "player.io",
        DecodeError::Corrupt(_) => "player.corrupt",
    }
}
const NO_OUTPUT: &str = "player.noOutput";

/// Errors that may mean the song's folder (e.g. a NAS share) dropped: re-probe it.
pub fn should_probe(e: &DecodeError) -> bool {
    matches!(e, DecodeError::NotFound | DecodeError::Io(_))
}

/// The root's path joined with the '/'-separated relative path.
pub fn song_path(roots: &[Root], s: &SongRow) -> Option<PathBuf> {
    let root = roots.iter().find(|r| r.id == s.root_id)?;
    Some(s.rel.split('/').filter(|p| !p.is_empty()).fold(PathBuf::from(&root.path), |acc, p| acc.join(p)))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlayerStateDto {
    pub id: Option<String>,
    pub playing: bool,
    pub pos: f64,
    pub dur: f64,
    pub shuffle: bool,
    pub repeat: String,
    pub volume: u8,
}

#[derive(Debug, Clone, Serialize)]
struct PosEvent {
    pos: f64,
}

#[derive(Debug, Clone, Serialize)]
struct ErrorEvent {
    id: Option<String>,
    reason: &'static str,
}

/// Saved modes: (shuffle, repeat, volume 0..100). Defaults match the web version.
pub fn load_settings(db: &Db) -> (bool, Repeat, u8) {
    let get = |k: &str| db.setting(k).ok().flatten();
    let shuffle = get("shuffle").is_some_and(|v| v == "true");
    let repeat = get("repeat").and_then(|v| Repeat::parse(&v)).unwrap_or(Repeat::All);
    // older versions could save shuffle + repeat one together; the modes are exclusive now
    let repeat = if shuffle { Repeat::All } else { repeat };
    let volume = get("volume").and_then(|v| v.parse::<u8>().ok()).map(|v| v.min(100)).unwrap_or(100);
    (shuffle, repeat, volume)
}

/// Counts one play per playback once enough of the song was heard: 30 s, or half of a
/// shorter song. Only steady progress counts, so seeking does not add or skip listening time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayCounter {
    listened: f64,
    last: Option<f64>,
    counted: bool,
}

impl PlayCounter {
    /// Largest step between two position updates that still counts as listening.
    const MAX_STEP: f64 = 1.5;
    pub fn threshold(dur: f64) -> f64 {
        if dur > 0.0 { 30.0_f64.min(dur / 2.0) } else { 30.0 }
    }
    /// True exactly once per playback, when the play should be recorded.
    pub fn on_position(&mut self, pos: f64, dur: f64) -> bool {
        if let Some(last) = self.last {
            let step = pos - last;
            if step > 0.0 && step <= Self::MAX_STEP {
                self.listened += step;
            }
        }
        self.last = Some(pos);
        if !self.counted && self.listened >= Self::threshold(dur) {
            self.counted = true;
            return true;
        }
        false
    }
}

/// Crossfade lengths offered in Settings (seconds); 0 is off.
pub const CROSSFADE_CHOICES: [u8; 7] = [0, 2, 4, 6, 8, 10, 12];
const CROSSFADE_KEY: &str = "crossfade";

fn folder_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Songs of one album played in a row (same album name, same folder) keep their own transitions.
fn same_album(a: &SongRow, b: &SongRow) -> bool {
    !a.album.trim().is_empty() && a.album == b.album && a.root_id == b.root_id && folder_of(&a.rel) == folder_of(&b.rel)
}

/// Whether to start blending into `next` now. Never under repeat-one, at the end of the
/// queue, for songs shorter than twice the crossfade, or between songs of one album.
pub fn should_crossfade(secs: u8, playing: bool, repeat_one: bool, pos: f64, dur: f64, cur: &SongRow, next: Option<&SongRow>) -> bool {
    let len = secs as f64;
    let Some(next) = next else { return false };
    secs > 0 && playing && !repeat_one && dur >= 2.0 * len && dur - pos <= len && !same_album(cur, next)
}

/// The quick part of the check, without the database: true once the song is in its last seconds.
fn near_end(secs: u8, playing: bool, repeat_one: bool, pos: f64, dur: f64) -> bool {
    let len = secs as f64;
    secs > 0 && playing && !repeat_one && dur >= 2.0 * len && dur - pos <= len
}

/// What the system media overlay shows.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaStatus {
    pub id: Option<String>,
    pub playing: bool,
    pub pos: f64,
    pub duration: f64,
}

pub struct Player {
    engine: OnceLock<Engine>,
    inner: Mutex<Inner>,
}

struct Inner {
    queue: Queue,
    id: Option<String>,
    playing: bool,
    /// the engine holds the current song (false after it ended, failed or stopped)
    loaded: bool,
    pos: f64,
    dur: f64,
    volume: u8,
    failures: usize,
    /// bumped by every user action / load; a pending error-skip only fires if unchanged
    gen: u64,
    /// engine epoch of the track we expect events from (from the last load/seek/stop)
    epoch: u64,
    /// reopened paused at this position; the song is loaded on the first play
    resume_at: Option<f64>,
    counter: PlayCounter,
    /// crossfade length in seconds (0 = off)
    crossfade: u8,
    /// the crossfade check for this song is done (it blended, or it must not)
    blend_checked: bool,
}

impl Inner {
    fn new(queue: Queue, volume: u8) -> Inner {
        Inner { queue, id: None, playing: false, loaded: false, pos: 0.0, dur: 0.0, volume, failures: 0, gen: 0, epoch: 0, resume_at: None, counter: PlayCounter::default(), crossfade: 0, blend_checked: false }
    }
}

impl Player {
    pub fn new(db: &Db) -> Player {
        let (shuffle, repeat, volume) = load_settings(db);
        let seed = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        let mut queue = Queue::new(seed);
        queue.set_repeat(repeat); // before shuffle: picking a repeat mode leaves shuffle
        queue.set_shuffle(shuffle);
        let mut inner = Inner::new(queue, volume);
        inner.crossfade = db.setting(CROSSFADE_KEY).ok().flatten().and_then(|v| v.parse::<u8>().ok())
            .filter(|v| CROSSFADE_CHOICES.contains(v)).unwrap_or(0);
        Player {
            engine: OnceLock::new(),
            inner: Mutex::new(inner),
        }
    }
    pub fn media_status(&self) -> MediaStatus {
        let i = self.inner();
        MediaStatus { id: i.id.clone(), playing: i.playing, pos: i.pos, duration: i.dur }
    }
    pub fn session(&self) -> crate::resume::Session {
        let i = self.inner();
        crate::resume::Session { queue: i.queue.snapshot(), id: i.id.clone(), pos: i.pos, playing: i.playing }
    }
    pub fn session_playing(&self) -> bool {
        self.inner().playing
    }
    /// Current song id and whether it is playing.
    pub fn status(&self) -> (Option<String>, bool) {
        let i = self.inner();
        (i.id.clone(), i.playing)
    }
    /// Stops playback for app exit and gives the decoder a moment to end its FFmpeg child.
    pub fn shutdown(&self) {
        {
            let mut i = self.inner();
            i.gen += 1;
            i.playing = false;
            i.loaded = false;
            self.retarget(&mut i, |e| e.stop());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    /// The song the player is on (the id the UI sees).
    pub fn current_id(&self) -> Option<String> {
        self.inner().id.clone()
    }
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn with_engine(&self, f: impl FnOnce(&Engine)) {
        if let Some(e) = self.engine.get() {
            f(e);
        }
    }
    /// Runs an epoch-changing engine call (load/seek/stop) and remembers the new epoch.
    fn retarget(&self, i: &mut Inner, f: impl FnOnce(&Engine) -> u64) {
        if let Some(e) = self.engine.get() {
            i.epoch = f(e);
        }
    }
}

/// Starts the audio engine; call once after `AppState` is managed.
pub fn init(app: &AppHandle) {
    let state = app.state::<AppState>();
    let h = app.clone();
    let engine = Engine::spawn(Box::new(move |epoch, ev| handle_event(&h, epoch, ev)));
    engine.set_volume(state.player.inner().volume as f32 / 100.0);
    let _ = state.player.engine.set(engine);
    restore_session(&state);
}

/// Puts the last session back, paused. Nothing is loaded until the user presses play.
fn restore_session(state: &AppState) {
    let (saved, songs) = {
        let db = state.db();
        (crate::resume::read(&db), db.song_ids().unwrap_or_default())
    };
    let Some((queue, pos)) = saved else { return };
    let mut i = state.player.inner();
    let duration_of = |id: &str| state.db().song(id).ok().flatten().map_or(0.0, |s| s.duration);
    restore_inner(&mut i, queue, pos, &|id| songs.contains(id), &duration_of);
}

fn restore_inner(
    i: &mut Inner,
    queue: QueueSnapshot,
    saved: Option<SavedPos>,
    exists: &dyn Fn(&str) -> bool,
    duration_of: &dyn Fn(&str) -> f64,
) {
    if !i.queue.restore(queue, exists) {
        return;
    }
    let id = i.queue.current().map(str::to_string);
    i.dur = id.as_deref().map_or(0.0, duration_of);
    i.pos = saved.filter(|s| Some(&s.id) == id.as_ref()).map_or(0.0, |s| start_pos(s.pos, i.dur));
    i.resume_at = (i.pos > 0.0).then_some(i.pos);
    i.id = id;
    i.playing = false;
    i.loaded = false;
}

/// The volume balance setting changed: applies it to the song playing now.
pub fn refresh_gain(app: &AppHandle) {
    let state = app.state::<AppState>();
    let i = state.player.inner();
    let Some(id) = i.id.clone() else { return };
    let song = state.db().song(&id).ok().flatten();
    if let Some(song) = song {
        let gain = crate::loudness::song_gain(app, &song, &i.queue.around());
        state.player.with_engine(|e| e.set_gain(gain));
    }
}

/// Songs just hidden from the library leave the queue (the one playing now finishes first), so
/// "next" does not land on songs the user no longer sees.
pub fn drop_hidden(app: &AppHandle, ids: &[String]) {
    let set: std::collections::HashSet<String> = ids.iter().cloned().collect();
    let state = app.state::<AppState>();
    let changed = state.player.inner().queue.drop_songs(&set);
    if changed {
        emit_queue(app);
    }
}

/// Songs whose files were renamed keep their place in the queue.
pub fn follow_renames(app: &AppHandle, moved: &[(String, String)]) {
    if moved.is_empty() {
        return;
    }
    let map: HashMap<String, String> = moved.iter().cloned().collect();
    let state = app.state::<AppState>();
    let mut i = state.player.inner();
    i.queue.remap(&map);
    if let Some(new) = i.id.as_ref().and_then(|id| map.get(id)).cloned() {
        i.id = Some(new);
    }
    emit_state(app, &i);
    emit_queue(app);
}

fn dto(i: &Inner) -> PlayerStateDto {
    PlayerStateDto {
        id: i.id.clone(),
        playing: i.playing,
        pos: i.pos,
        dur: i.dur,
        shuffle: i.queue.shuffle(),
        repeat: i.queue.repeat().as_str().to_string(),
        volume: i.volume,
    }
}

fn emit_state(app: &AppHandle, i: &Inner) {
    let _ = app.emit("player://state", dto(i));
    crate::tray::notify(app);
    crate::media::notify(app);
    crate::netcover::notify(app);
    crate::resume::notify(app);
}

/// The queue view changed (no payload; the UI re-fetches `player_queue`).
fn emit_queue(app: &AppHandle) {
    let _ = app.emit("player://queue", ());
    crate::resume::notify(app);
}

/// How many upcoming source songs `player_queue` returns.
pub const CTX_LIMIT: usize = 200;

#[derive(Debug, Clone, Serialize)]
pub struct QueueDto {
    pub now: Option<String>,
    pub up: Vec<String>,
    pub ctx: Vec<String>,
    pub ctx_total: usize,
}

fn queue_dto(i: &Inner) -> QueueDto {
    let (ctx, ctx_total) = i.queue.upcoming(CTX_LIMIT);
    QueueDto { now: i.id.clone(), up: i.queue.up_next().to_vec(), ctx, ctx_total }
}

fn save(state: &AppState, key: &str, value: &str) {
    if let Err(e) = state.db().set_setting(key, value) {
        eprintln!("linger: cannot save setting {key}: {e}");
    }
}

/// Loads the queue's current song into the engine. Lock order: player inner → db.
fn load_current(app: &AppHandle, state: &AppState, i: &mut Inner, autoplay: bool) {
    load_blended(app, state, i, autoplay, None);
}

/// `load_current`, blending out of the song playing now over `blend` (crossfade).
fn load_blended(app: &AppHandle, state: &AppState, i: &mut Inner, autoplay: bool, blend: Option<Duration>) {
    i.resume_at = None;
    i.counter = PlayCounter::default();
    i.blend_checked = false;
    i.gen += 1;
    i.pos = 0.0;
    i.id = i.queue.current().map(str::to_string);
    let Some(id) = i.id.clone() else {
        i.playing = false;
        i.loaded = false;
        state.player.retarget(i, |e| e.stop());
        return;
    };
    let found = {
        let db = state.db();
        match (db.song(&id), db.roots()) {
            (Ok(Some(song)), Ok(roots)) => song_path(&roots, &song).map(|p| (p, song)),
            _ => None,
        }
    };
    let Some((path, song)) = found else {
        i.dur = 0.0;
        fail(app, i, DecodeError::NotFound);
        return;
    };
    i.dur = song.duration;
    i.playing = autoplay;
    i.loaded = true;
    let gain = crate::loudness::song_gain(app, &song, &i.queue.around());
    state.player.retarget(i, |e| e.load(path, song.start_ms, song.end_ms, autoplay, gain, blend));
}

/// Starts the unloaded current song, from the remembered position if there is one.
fn start_current(app: &AppHandle, state: &AppState, i: &mut Inner) {
    let at = i.resume_at;
    load_current(app, state, i, at.is_none());
    if let (Some(secs), true) = (at, i.loaded) {
        i.gen += 1;
        i.pos = secs;
        state.player.retarget(i, |e| e.seek(secs));
        i.playing = true;
        state.player.with_engine(|e| e.play());
    }
}

/// A song could not be played: report it, then skip after 1.2 s or stop. On a not-found / IO
/// error the song's folder is re-probed first (off the player lock); if it is unreachable,
/// playback stops right away and the folder is marked offline.
fn fail(app: &AppHandle, i: &mut Inner, e: DecodeError) {
    eprintln!("linger: cannot play {:?}: {e}", i.id);
    let _ = app.emit("player://error", ErrorEvent { id: i.id.clone(), reason: error_reason(&e) });
    i.loaded = false;
    i.failures += 1;
    let action = on_error(i.failures, i.queue.total_len());
    if action == ErrorAction::Stop {
        i.playing = false;
        i.failures = 0;
    }
    let probe = should_probe(&e).then(|| i.id.clone()).flatten();
    if probe.is_none() && action == ErrorAction::Stop {
        return;
    }
    let gen = i.gen;
    let app = app.clone();
    let _ = std::thread::Builder::new().name("linger-skip".into()).spawn(move || {
        let started = std::time::Instant::now();
        let state = app.state::<AppState>();
        if let Some(id) = probe {
            if probe_song_root(&app, &state, &id) == Some(false) {
                let mut i = state.player.inner();
                if i.gen == gen && i.playing {
                    i.playing = false;
                    i.failures = 0;
                    emit_state(&app, &i);
                }
                return;
            }
        }
        let ErrorAction::SkipAfter(d) = action else { return };
        std::thread::sleep(d.saturating_sub(started.elapsed()));
        let mut i = state.player.inner();
        if i.gen != gen {
            return; // the user did something else meanwhile
        }
        // under repeat-one a broken song must not retry itself
        let auto = i.queue.repeat() != Repeat::One;
        if i.queue.next(auto).is_some() {
            load_current(&app, &state, &mut i, true);
        } else {
            i.playing = false;
        }
        emit_state(&app, &i);
        emit_queue(&app);
    });
}

/// Probes the folder of song `id` (≤ 3 s, no locks held). Returns Some(false) when it is
/// unreachable; it is then marked offline and "library://online" (the roots list, same payload
/// as "library://roots") is emitted. Not "library://roots": the UI reads that as a scan start.
fn probe_song_root(app: &AppHandle, state: &AppState, id: &str) -> Option<bool> {
    let root = {
        let db = state.db();
        let song = db.song(id).ok().flatten()?;
        db.roots().ok()?.into_iter().find(|r| r.id == song.root_id)?
    };
    if crate::scan::root_online(std::path::Path::new(&root.path), PROBE_TIMEOUT) {
        return Some(true);
    }
    if state.mark_offline(root.id) {
        if let Ok(dto) = crate::commands::library::roots_dto(&state.db(), &state.online()) {
            let _ = app.emit("library://online", dto);
        }
    }
    Some(false)
}

/// What `handle_event` must do after the state update in `apply_event`.
#[derive(Debug, Clone, PartialEq)]
enum Effect {
    /// stale event (an older track, or from before a seek): nothing changed
    Ignore,
    Pos(f64),
    /// the queue advanced: load its current song
    Load,
    /// the queue ran out
    Stopped,
    Fail(DecodeError),
    NoOutput,
}

/// The state part of event handling, run under the `inner` lock. Events whose epoch is not
/// the one of our last load/seek/stop are dropped here: an engine thread may emit an event
/// for track A just before a user `next` (holding the lock) loads B.
fn apply_event(i: &mut Inner, epoch: u64, ev: EngineEvent) -> Effect {
    if epoch != i.epoch {
        return Effect::Ignore;
    }
    match ev {
        EngineEvent::Position(pos) => {
            i.pos = pos;
            i.failures = 0; // audio is actually coming out
            Effect::Pos(pos)
        }
        EngineEvent::Ended => {
            i.failures = 0;
            if i.queue.next(true).is_some() {
                Effect::Load
            } else {
                // end of the queue: keep the last song shown, stopped at its start
                i.playing = false;
                i.loaded = false;
                i.pos = 0.0;
                Effect::Stopped
            }
        }
        EngineEvent::Error(e) => Effect::Fail(e),
        EngineEvent::NoOutput => {
            i.playing = false;
            i.loaded = false;
            Effect::NoOutput
        }
    }
}

/// Adds a play to the listening recap. Lock order: player inner → db.
fn record_play(app: &AppHandle, state: &AppState, id: &str, dur: f64) {
    let db = state.db();
    let Ok(Some(song)) = db.song(id) else { return };
    let snap = crate::db::Snapshot { title: song.title, artist: song.artist, album: song.album, duration: song.duration, size: song.size };
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    match db.record_play(id, &snap, at, dur.max(0.0)) {
        Ok(()) => { let _ = app.emit("recap://changed", ()); }
        Err(e) => eprintln!("linger: cannot record a play: {e}"),
    }
}

/// Starts the crossfade into the next song when it is due. Returns whether it started.
fn blend_into_next(app: &AppHandle, state: &AppState, i: &mut Inner, pos: f64) -> bool {
    let repeat_one = i.queue.repeat() == Repeat::One;
    if i.blend_checked || !near_end(i.crossfade, i.playing, repeat_one, pos, i.dur) {
        return false;
    }
    i.blend_checked = true;
    let (Some(cur_id), Some(next_id)) = (i.id.clone(), i.queue.peek_next_auto()) else { return false };
    let (cur, next) = {
        let db = state.db();
        (db.song(&cur_id).ok().flatten(), db.song(&next_id).ok().flatten())
    };
    let Some(cur) = cur else { return false };
    if !should_crossfade(i.crossfade, i.playing, repeat_one, pos, i.dur, &cur, next.as_ref()) {
        return false;
    }
    i.failures = 0;
    i.queue.next(true);
    load_blended(app, state, i, true, Some(Duration::from_secs(i.crossfade as u64)));
    emit_queue(app);
    true
}

fn handle_event(app: &AppHandle, epoch: u64, ev: EngineEvent) {
    let state = app.state::<AppState>();
    let mut i = state.player.inner();
    match apply_event(&mut i, epoch, ev) {
        Effect::Ignore => return,
        Effect::Pos(pos) => {
            let _ = app.emit("player://pos", PosEvent { pos });
            let dur = i.dur;
            if i.counter.on_position(pos, dur) {
                if let Some(id) = i.id.clone() {
                    record_play(app, &state, &id, i.dur);
                }
            }
            if !blend_into_next(app, &state, &mut i, pos) {
                return;
            }
        }
        Effect::Load => {
            load_current(app, &state, &mut i, true);
            emit_queue(app);
        }
        Effect::Stopped => {}
        Effect::Fail(e) => fail(app, &mut i, e),
        Effect::NoOutput => {
            let _ = app.emit("player://error", ErrorEvent { id: i.id.clone(), reason: NO_OUTPUT });
        }
    }
    emit_state(app, &i);
}

/// The crossfade length in seconds (0 = off).
#[tauri::command]
pub fn player_crossfade(state: State<'_, AppState>) -> u8 {
    state.player.inner().crossfade
}

#[tauri::command]
pub fn player_set_crossfade(secs: u8, state: State<'_, AppState>) -> Result<(), String> {
    if !CROSSFADE_CHOICES.contains(&secs) {
        return Err(format!("crossfade {secs}"));
    }
    state.player.inner().crossfade = secs;
    state.db().set_setting(CROSSFADE_KEY, &secs.to_string()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn player_play_list(ids: Vec<String>, start: usize, shuffle: bool, app: AppHandle, state: State<'_, AppState>) {
    let mut i = state.player.inner();
    play_list_locked(&app, &state, &mut i, ids, start, shuffle);
}

fn play_list_locked(app: &AppHandle, state: &AppState, i: &mut Inner, ids: Vec<String>, start: usize, shuffle: bool) {
    if ids.is_empty() {
        return;
    }
    let was = i.queue.shuffle();
    i.queue.play_list(ids, start, shuffle);
    if i.queue.shuffle() != was {
        save(state, "shuffle", "true");
        save(state, "repeat", "all");
    }
    i.failures = 0;
    load_current(app, state, i, true);
    emit_state(app, i);
    emit_queue(app);
}

#[tauri::command]
pub fn player_toggle(app: AppHandle, state: State<'_, AppState>) {
    let mut i = state.player.inner();
    if i.id.is_none() {
        return;
    }
    if !i.loaded {
        i.failures = 0;
        start_current(&app, &state, &mut i);
    } else if i.playing {
        i.playing = false;
        state.player.with_engine(|e| e.pause());
    } else {
        i.playing = true;
        state.player.with_engine(|e| e.play());
    }
    emit_state(&app, &i);
}

#[tauri::command]
pub fn player_next(app: AppHandle, state: State<'_, AppState>) {
    let mut i = state.player.inner();
    if i.queue.next(false).is_none() {
        return;
    }
    i.failures = 0;
    load_current(&app, &state, &mut i, true);
    emit_state(&app, &i);
    emit_queue(&app);
}

#[tauri::command]
pub fn player_prev(app: AppHandle, state: State<'_, AppState>) {
    let mut i = state.player.inner();
    if i.loaded && i.pos > PREV_RESTART_SECS {
        i.gen += 1;
        i.pos = 0.0;
        state.player.retarget(&mut i, |e| e.seek(0.0));
    } else if i.resume_at.is_some_and(|at| at > PREV_RESTART_SECS) {
        // reopened partway through: "previous" restarts this song, as it does while playing
        i.failures = 0;
        load_current(&app, &state, &mut i, true);
    } else {
        if i.queue.prev().is_none() {
            return;
        }
        i.failures = 0;
        load_current(&app, &state, &mut i, true);
        emit_queue(&app);
    }
    emit_state(&app, &i);
}

#[tauri::command]
pub fn player_seek(secs: f64, app: AppHandle, state: State<'_, AppState>) {
    let mut i = state.player.inner();
    if i.id.is_none() || !secs.is_finite() {
        return;
    }
    let secs = if i.dur > 0.0 { secs.clamp(0.0, i.dur) } else { secs.max(0.0) };
    if !i.loaded {
        // ended/stopped: reload paused at the new spot
        load_current(&app, &state, &mut i, false);
        if !i.loaded {
            emit_state(&app, &i);
            return;
        }
    }
    i.gen += 1;
    i.pos = secs;
    state.player.retarget(&mut i, |e| e.seek(secs));
    emit_state(&app, &i);
}

#[tauri::command]
pub fn player_set_volume(volume: u8, app: AppHandle, state: State<'_, AppState>) {
    let mut i = state.player.inner();
    i.volume = volume.min(100);
    let v = i.volume;
    state.player.with_engine(|e| e.set_volume(v as f32 / 100.0));
    save(&state, "volume", &v.to_string());
    emit_state(&app, &i);
}

#[tauri::command]
pub fn player_set_shuffle(on: bool, app: AppHandle, state: State<'_, AppState>) {
    let mut i = state.player.inner();
    i.queue.set_shuffle(on);
    save(&state, "shuffle", if on { "true" } else { "false" });
    save(&state, "repeat", i.queue.repeat().as_str());
    emit_state(&app, &i);
    emit_queue(&app); // toggling rebuilds the source order
}

#[tauri::command]
pub fn player_set_repeat(mode: String, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let r = Repeat::parse(&mode).ok_or_else(|| format!("unknown repeat mode: {mode}"))?;
    let mut i = state.player.inner();
    let was = i.queue.shuffle();
    i.queue.set_repeat(r);
    save(&state, "repeat", r.as_str());
    save(&state, "shuffle", "false");
    emit_state(&app, &i);
    if was {
        emit_queue(&app); // leaving shuffle rebuilds the source order
    }
    Ok(())
}

#[tauri::command]
pub fn player_queue(state: State<'_, AppState>) -> QueueDto {
    queue_dto(&state.player.inner())
}

#[tauri::command]
pub fn player_queue_add(ids: Vec<String>, next: bool, app: AppHandle, state: State<'_, AppState>) {
    if ids.is_empty() {
        return;
    }
    let mut i = state.player.inner();
    if i.id.is_none() {
        play_list_locked(&app, &state, &mut i, ids, 0, false);
        return;
    }
    if next {
        i.queue.add_next(ids);
    } else {
        i.queue.add_last(ids);
    }
    emit_queue(&app);
}

/// The queue entry at `index` must still be `id` (the drawer's view may be stale after a song change).
fn check_at(i: &Inner, part: Part, index: usize, id: &str) -> Result<(), String> {
    if i.queue.at(part, index) == Some(id) { Ok(()) } else { Err("queue.badIndex".into()) }
}

#[tauri::command]
pub fn player_queue_remove(part: String, index: usize, id: String, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let part = Part::parse(&part).ok_or("queue.badPart")?;
    let mut i = state.player.inner();
    check_at(&i, part, index, &id)?;
    if !i.queue.remove(part, index) {
        return Err("queue.badIndex".into());
    }
    drop(i);
    emit_queue(&app);
    Ok(())
}

#[tauri::command]
pub fn player_queue_move(part: String, from: usize, to: usize, id: String, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let part = Part::parse(&part).ok_or("queue.badPart")?;
    let mut i = state.player.inner();
    check_at(&i, part, from, &id)?;
    if !i.queue.move_item(part, from, to) {
        return Err("queue.badIndex".into());
    }
    drop(i);
    emit_queue(&app);
    Ok(())
}

#[tauri::command]
pub fn player_queue_jump(part: String, index: usize, id: String, app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let part = Part::parse(&part).ok_or("queue.badPart")?;
    let mut i = state.player.inner();
    check_at(&i, part, index, &id)?;
    if i.queue.jump(part, index).is_none() {
        return Err("queue.badIndex".into());
    }
    i.failures = 0;
    load_current(&app, &state, &mut i, true);
    emit_state(&app, &i);
    emit_queue(&app);
    Ok(())
}

#[tauri::command]
pub fn player_queue_clear(app: AppHandle, state: State<'_, AppState>) {
    state.player.inner().queue.clear_up();
    emit_queue(&app);
}

#[tauri::command]
pub fn player_state(state: State<'_, AppState>) -> PlayerStateDto {
    dto(&state.player.inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn queue_of(ids: &[&str], pos: usize) -> QueueSnapshot {
        QueueSnapshot { up: vec![], extra: None, items: ids.iter().map(|s| s.to_string()).collect(), order: (0..ids.len()).collect(), pos }
    }

    #[test]
    fn a_play_counts_once_after_thirty_seconds_or_half_the_song() {
        let mut c = PlayCounter::default();
        let mut hits = 0;
        for k in 0..=200 { if c.on_position(k as f64 * 0.25, 300.0) { hits += 1; assert!((k as f64 * 0.25 - 30.0).abs() < 0.01); } }
        assert_eq!(hits, 1);
        let mut short = PlayCounter::default();
        let at = (0..=100).map(|k| k as f64 * 0.25).find(|&p| short.on_position(p, 40.0));
        assert_eq!(at, Some(20.0));
        assert_eq!(PlayCounter::threshold(0.0), 30.0);
    }

    #[test]
    fn seeking_neither_adds_nor_skips_listening_time() {
        let mut c = PlayCounter::default();
        for k in 0..=40 { assert!(!c.on_position(k as f64 * 0.25, 300.0)); } // 10 s
        assert!(!c.on_position(200.0, 300.0)); // jumped ahead
        for k in 1..=40 { assert!(!c.on_position(200.0 + k as f64 * 0.25, 300.0)); } // 10 s more
        assert!(!c.on_position(5.0, 300.0)); // jumped back
        let more = (1..=40).map(|k| 5.0 + k as f64 * 0.25).filter(|&p| c.on_position(p, 300.0)).count();
        assert_eq!(more, 1);
    }

    #[test]
    fn reopening_restores_paused_at_the_position() {
        let mut i = Inner::new(Queue::new(1), 80);
        let saved = SavedPos { id: "b".into(), pos: 42.0 };
        restore_inner(&mut i, queue_of(&["a", "b"], 1), Some(saved), &|_| true, &|_| 200.0);
        assert_eq!(i.id.as_deref(), Some("b"));
        assert_eq!((i.pos, i.dur, i.playing, i.loaded, i.resume_at), (42.0, 200.0, false, false, Some(42.0)));
    }

    #[test]
    fn a_position_for_another_song_is_ignored() {
        let mut i = Inner::new(Queue::new(1), 80);
        let saved = SavedPos { id: "gone".into(), pos: 42.0 };
        restore_inner(&mut i, queue_of(&["gone", "b"], 0), Some(saved), &|id| id != "gone", &|_| 200.0);
        assert_eq!(i.id.as_deref(), Some("b"));
        assert_eq!((i.pos, i.resume_at), (0.0, None));
    }

    #[test]
    fn nothing_left_means_a_fresh_start() {
        let mut i = Inner::new(Queue::new(1), 80);
        restore_inner(&mut i, queue_of(&["a"], 0), None, &|_| false, &|_| 200.0);
        assert_eq!((i.id.clone(), i.resume_at), (None, None));
    }

    #[test]
    fn all_failing_queue_stops() {
        assert_eq!(on_error(3, 3), ErrorAction::Stop);
        assert_eq!(on_error(1, 3), ErrorAction::SkipAfter(Duration::from_millis(1200)));
        assert_eq!(on_error(2, 3), ErrorAction::SkipAfter(Duration::from_millis(1200)));
        assert_eq!(on_error(1, 1), ErrorAction::Stop);
        assert_eq!(on_error(5, 3), ErrorAction::Stop);
        assert_eq!(on_error(1, 0), ErrorAction::Stop);
    }

    #[test]
    fn long_queue_stops_after_three_failures() {
        assert_eq!(on_error(1, 900), ErrorAction::SkipAfter(Duration::from_millis(1200)));
        assert_eq!(on_error(2, 900), ErrorAction::SkipAfter(Duration::from_millis(1200)));
        assert_eq!(on_error(3, 900), ErrorAction::Stop);
        assert_eq!(on_error(4, 900), ErrorAction::Stop);
    }

    #[test]
    fn queue_part_parses() {
        assert_eq!(Part::parse("up"), Some(Part::Up));
        assert_eq!(Part::parse("x"), None);
    }

    #[test]
    fn io_and_not_found_reprobe_the_folder() {
        assert!(should_probe(&DecodeError::NotFound));
        assert!(should_probe(&DecodeError::Io("x".into())));
        assert!(!should_probe(&DecodeError::NeedFfmpeg));
        assert!(!should_probe(&DecodeError::Unsupported));
        assert!(!should_probe(&DecodeError::Corrupt("x".into())));
    }

    #[test]
    fn reasons_are_i18n_keys() {
        assert_eq!(error_reason(&DecodeError::NotFound), "player.notFound");
        assert_eq!(error_reason(&DecodeError::NeedFfmpeg), "player.needFfmpeg");
        assert_eq!(error_reason(&DecodeError::Corrupt("x".into())), "player.corrupt");
    }

    #[test]
    fn song_path_joins_root_and_rel() {
        let db = Db::open_in_memory().unwrap();
        let root = db.add_root(r"\\nas\music").unwrap();
        let mut s = test_song(root.id, "Kai/a b/x.flac");
        let p = song_path(&[Root { id: 99, path: "/nope".into() }, root.clone()], &s).unwrap();
        assert_eq!(p, Path::new(r"\\nas\music").join("Kai").join("a b").join("x.flac"));
        s.root_id = 12345;
        assert_eq!(song_path(&[root], &s), None);
    }

    #[test]
    fn settings_round_trip_with_defaults() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(load_settings(&db), (false, Repeat::All, 100));
        db.set_setting("shuffle", "true").unwrap();
        db.set_setting("repeat", "one").unwrap();
        db.set_setting("volume", "35").unwrap();
        // shuffle and repeat one can't both be on: shuffle wins, repeat falls back to list
        assert_eq!(load_settings(&db), (true, Repeat::All, 35));
        db.set_setting("shuffle", "false").unwrap();
        assert_eq!(load_settings(&db), (false, Repeat::One, 35));
        db.set_setting("shuffle", "true").unwrap();
        db.set_setting("repeat", "bogus").unwrap();
        db.set_setting("volume", "900").unwrap();
        assert_eq!(load_settings(&db), (true, Repeat::All, 100));
        let p = Player::new(&db);
        assert!(p.inner().queue.shuffle());
    }

    fn inner_with(n: usize, epoch: u64) -> Inner {
        let mut q = Queue::new(1);
        q.play_list((0..n).map(|k| format!("s{k}")).collect(), 0, false);
        let mut i = Inner::new(q, 100);
        i.id = Some("s0".into());
        i.playing = true;
        i.loaded = true;
        i.epoch = epoch;
        i
    }

    #[test]
    fn stale_events_are_ignored() {
        // track A (epoch 1) ended, but the user's `next` already loaded B (epoch 2)
        let mut i = inner_with(3, 1);
        i.queue.next(false);
        i.epoch = 2;
        i.pos = 1.5;
        i.failures = 2;
        assert_eq!(apply_event(&mut i, 1, EngineEvent::Ended), Effect::Ignore);
        assert_eq!(i.queue.current(), Some("s1"), "queue must not advance past the user's pick");
        assert_eq!(apply_event(&mut i, 1, EngineEvent::Error(DecodeError::NotFound)), Effect::Ignore);
        assert_eq!(apply_event(&mut i, 1, EngineEvent::Position(99.0)), Effect::Ignore);
        assert_eq!(apply_event(&mut i, 1, EngineEvent::NoOutput), Effect::Ignore);
        assert_eq!((i.pos, i.failures, i.playing, i.loaded), (1.5, 2, true, true));
        // events of the current track still apply
        assert_eq!(apply_event(&mut i, 2, EngineEvent::Position(3.0)), Effect::Pos(3.0));
        assert_eq!((i.pos, i.failures), (3.0, 0));
        assert_eq!(apply_event(&mut i, 2, EngineEvent::Ended), Effect::Load);
        assert_eq!(i.queue.current(), Some("s2"));
        assert_eq!(apply_event(&mut i, 2, EngineEvent::Error(DecodeError::NotFound)), Effect::Fail(DecodeError::NotFound));
    }

    #[test]
    fn ended_at_queue_end_starts_over() {
        // playback never stops by itself: the last song ending starts the list again
        let mut i = inner_with(1, 4);
        assert_eq!(apply_event(&mut i, 4, EngineEvent::Ended), Effect::Load);
        assert_eq!(i.queue.current(), Some("s0"));
        let mut i = inner_with(1, 4);
        assert_eq!(apply_event(&mut i, 4, EngineEvent::NoOutput), Effect::NoOutput);
        assert!(!i.playing && !i.loaded);
    }

    #[test]
    fn crossfade_only_between_songs_of_different_albums_near_the_end() {
        let song = |root: i64, rel: &str, album: &str| SongRow { album: album.into(), ..test_song(root, rel) };
        let cur = song(1, "A/1.flac", "Blue");
        let other = song(1, "B/1.flac", "Red");
        let next = Some(&other);
        assert!(should_crossfade(6, true, false, 195.0, 200.0, &cur, next));
        assert!(!should_crossfade(6, true, false, 190.0, 200.0, &cur, next), "too early");
        assert!(!should_crossfade(0, true, false, 195.0, 200.0, &cur, next), "off");
        assert!(!should_crossfade(6, false, false, 195.0, 200.0, &cur, next), "paused");
        assert!(!should_crossfade(6, true, true, 195.0, 200.0, &cur, next), "repeat one");
        assert!(!should_crossfade(6, true, false, 195.0, 200.0, &cur, None), "last song");
        assert!(!should_crossfade(6, true, false, 8.0, 11.0, &cur, next), "shorter than twice the crossfade");
        let same = song(1, "A/2.flac", "Blue");
        assert!(!should_crossfade(6, true, false, 195.0, 200.0, &cur, Some(&same)), "same album");
        let elsewhere = song(1, "C/2.flac", "Blue");
        assert!(should_crossfade(6, true, false, 195.0, 200.0, &cur, Some(&elsewhere)), "same name, other folder");
        let untitled = (song(1, "A/1.flac", ""), song(1, "A/2.flac", ""));
        assert!(should_crossfade(6, true, false, 195.0, 200.0, &untitled.0, Some(&untitled.1)), "no album name");
    }

    fn test_song(root_id: i64, rel: &str) -> SongRow {
        SongRow { added: None, id: "x".into(), root_id, file_id: 1, rel: rel.into(), ext: "flac".into(), codec: "flac".into(),
            bitrate: 0, size: 0, cover: 0, title: String::new(), artist: String::new(), album: String::new(),
            track: 0, start_ms: 0, end_ms: None, duration: 0.0, mtime: 0 }
    }
}
