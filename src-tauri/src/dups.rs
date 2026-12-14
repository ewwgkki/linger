//! Duplicate songs: the same song stored more than once (another folder, another format).
//!
//! Songs with the same title and artist whose lengths differ by at most [`MAX_GAP`] seconds are
//! one song. The library shows one of them (the best copy, or the one the user picked) and keeps
//! the others as spares; files are never touched.

use std::collections::{HashMap, HashSet};

use crate::commands::library::SongDto;

/// Largest difference in length (seconds) between two copies of one song.
pub const MAX_GAP: f64 = 2.0;
/// Setting: "0" turns merging off (on by default).
pub const SETTING: &str = "merge_dups";
/// Setting: JSON list of the spare copies already reported after a scan.
pub const SEEN: &str = "dup_seen";

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// What makes songs candidates for being one song: title and artist, compared loosely.
/// None when either is missing (an unknown artist says too little to merge on).
pub fn key_of(title: &str, artist: &str) -> Option<String> {
    let (t, a) = (norm(title), norm(artist));
    if t.is_empty() || a.is_empty() {
        return None;
    }
    Some(format!("{t}\u{1f}{a}"))
}

/// The user's choice for one key.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pref {
    /// the copy to show (when it is one of the group and can be played)
    pub keep: Option<String>,
    /// show every copy on its own
    pub split: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub key: String,
    /// the copy shown first, then the spares from best to worst
    pub ids: Vec<String>,
    /// the shown copy is the user's pick
    pub picked: bool,
    pub split: bool,
}

const LOSSLESS: &[&str] = &["pcm", "flac", "alac", "ape", "wavpack", "tta"];

/// Best first: playable now, lossless, higher bitrate, bigger file; then by id so the choice is stable.
fn rank(a: &SongDto, b: &SongDto) -> std::cmp::Ordering {
    let k = |s: &SongDto| (s.av, LOSSLESS.contains(&s.c.as_str()), s.br, s.z);
    k(b).cmp(&k(a)).then_with(|| a.id.cmp(&b.id))
}

/// Groups of duplicates among `songs` (each group has at least two songs). Two tracks of one
/// file (a CUE sheet) are never the same song.
pub fn find(songs: &[SongDto], prefs: &HashMap<String, Pref>) -> Vec<Group> {
    let mut by_key: HashMap<String, Vec<&SongDto>> = HashMap::new();
    for s in songs {
        if let Some(k) = key_of(&s.t, &s.a) {
            by_key.entry(k).or_default().push(s);
        }
    }
    let mut out = Vec::new();
    for (key, mut list) in by_key {
        if list.len() < 2 {
            continue;
        }
        list.sort_by(|a, b| a.s.total_cmp(&b.s).then_with(|| a.id.cmp(&b.id)));
        let pref = prefs.get(&key).cloned().unwrap_or_default();
        let mut i = 0;
        while i < list.len() {
            // one cluster: songs no longer than MAX_GAP past its shortest
            let first = list[i].s;
            let mut j = i;
            while j < list.len() && list[j].s - first <= MAX_GAP {
                j += 1;
            }
            let mut members: Vec<&SongDto> = Vec::new();
            let mut files: HashSet<(i64, &str)> = HashSet::new();
            for s in &list[i..j] {
                if files.insert((s.r, s.p.as_str())) {
                    members.push(s);
                }
            }
            i = j;
            if members.len() < 2 {
                continue;
            }
            members.sort_by(|a, b| rank(a, b));
            let mut picked = false;
            if let Some(keep) = &pref.keep {
                if let Some(pos) = members.iter().position(|s| &s.id == keep) {
                    // a pick that cannot be played right now (its folder is offline) gives way
                    if members[pos].av || !members[0].av {
                        let s = members.remove(pos);
                        members.insert(0, s);
                        picked = true;
                    }
                }
            }
            out.push(Group { key: key.clone(), ids: members.iter().map(|s| s.id.clone()).collect(), picked, split: pref.split });
        }
    }
    out.sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.ids.cmp(&b.ids)));
    out
}

/// Leaves only the shown copy of each merged group in `songs`; returns the spares (in library order).
pub fn take_spares(songs: &mut Vec<SongDto>, groups: &[Group]) -> Vec<SongDto> {
    let spare: HashSet<&str> = groups.iter().filter(|g| !g.split).flat_map(|g| g.ids[1..].iter().map(String::as_str)).collect();
    if spare.is_empty() {
        return Vec::new();
    }
    let (keep, out): (Vec<SongDto>, Vec<SongDto>) = std::mem::take(songs).into_iter().partition(|s| !spare.contains(s.id.as_str()));
    *songs = keep;
    out
}

/// Every id together with the other copies of its merged group.
pub fn expand(ids: &[String], groups: &[Group]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    for id in ids {
        let g = groups.iter().find(|g| !g.split && g.ids.contains(id));
        for x in g.map_or_else(|| vec![id.clone()], |g| g.ids.clone()) {
            if seen.insert(x.clone()) {
                out.push(x);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, t: &str, a: &str, secs: f64, c: &str, br: u32) -> SongDto {
        SongDto {
            id: id.into(), t: t.into(), a: a.into(), b: String::new(), n: 0, s: secs, c: c.into(), f: c.into(), br, z: br as u64,
            pc: 0, r: 1, p: format!("{id}.{c}"), st: 0, av: true, ad: 0, mc: None,
        }
    }

    #[test]
    fn same_title_artist_and_length_is_one_song_best_copy_first() {
        let songs = vec![
            s("a", "晴天", "周杰伦", 269.0, "mp3", 128),
            s("b", " 晴天", "周杰伦 ", 270.5, "flac", 900),
            s("c", "晴天", "周杰伦", 269.4, "mp3", 320),
            s("d", "晴天", "周杰伦", 300.0, "mp3", 320), // live version: too long
            s("e", "七里香", "周杰伦", 269.0, "mp3", 320),
        ];
        let g = find(&songs, &HashMap::new());
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].ids, ["b", "c", "a"]);
        assert!(!g[0].picked && !g[0].split);
    }

    #[test]
    fn needs_title_and_artist() {
        let songs = vec![s("a", "Intro", "", 60.0, "mp3", 320), s("b", "Intro", "", 60.0, "mp3", 320)];
        assert!(find(&songs, &HashMap::new()).is_empty());
    }

    #[test]
    fn tracks_of_one_file_stay_apart() {
        let mut a = s("a", "Intro", "X", 60.0, "flac", 900);
        let mut b = s("b", "Intro", "X", 60.0, "flac", 900);
        a.p = "disc.flac".into();
        b.p = "disc.flac".into();
        assert!(find(&[a, b], &HashMap::new()).is_empty());
    }

    #[test]
    fn lengths_chain_from_the_shortest() {
        // 100 and 103 are more than 2 s apart even though 101.8 sits between them
        let songs = vec![s("a", "T", "A", 100.0, "mp3", 320), s("b", "T", "A", 101.8, "mp3", 320), s("c", "T", "A", 103.0, "mp3", 320)];
        let g = find(&songs, &HashMap::new());
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].ids, ["a", "b"]);
    }

    #[test]
    fn offline_copies_give_way_and_picks_win() {
        let mut best = s("a", "T", "A", 100.0, "flac", 900);
        best.av = false;
        let songs = vec![best, s("b", "T", "A", 100.0, "mp3", 128), s("c", "T", "A", 100.0, "mp3", 320)];
        assert_eq!(find(&songs, &HashMap::new())[0].ids, ["c", "b", "a"]);
        let key = key_of("T", "A").unwrap();
        let pick = |id: &str| HashMap::from([(key.clone(), Pref { keep: Some(id.into()), split: false })]);
        let g = find(&songs, &pick("b"));
        assert_eq!((g[0].ids.clone(), g[0].picked), (vec!["b".to_string(), "c".into(), "a".into()], true));
        // the pick is offline: the best playable copy is shown instead
        assert_eq!(find(&songs, &pick("a"))[0].ids[0], "c");
        // a pick that is no longer in the group is ignored
        assert!(!find(&songs, &pick("zz"))[0].picked);
    }

    #[test]
    fn spares_leave_the_list_unless_split() {
        let mut songs = vec![s("a", "T", "A", 100.0, "mp3", 128), s("b", "T", "A", 100.0, "flac", 900), s("c", "U", "A", 1.0, "mp3", 1)];
        let g = find(&songs, &HashMap::new());
        let spares = take_spares(&mut songs, &g);
        assert_eq!(songs.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["b", "c"]);
        assert_eq!(spares.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["a"]);
        assert_eq!(expand(&["a".into(), "c".into()], &g), ["b", "a", "c"]);

        let mut songs = vec![s("a", "T", "A", 100.0, "mp3", 128), s("b", "T", "A", 100.0, "flac", 900)];
        let prefs = HashMap::from([(key_of("T", "A").unwrap(), Pref { keep: None, split: true })]);
        let g = find(&songs, &prefs);
        assert!(g[0].split);
        assert!(take_spares(&mut songs, &g).is_empty());
        assert_eq!(songs.len(), 2);
        assert_eq!(expand(&["a".into()], &g), ["a"]);
    }
}
