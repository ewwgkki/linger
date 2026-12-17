//! What a car shows when it browses Linger (Android Auto, and Bluetooth head units that can
//! browse): folders of songs built from the library, and the play queue for a song picked there.
//! The car draws its own screens; this only lists. The fixed top folders and their names are
//! on the Android side (`AutoService.kt`), in the phone's language.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use crate::commands::library::{LibraryDto, SongDto};
use crate::db::Db;

/// Longest "recently added" and "recently played" lists.
pub const RECENT: usize = 100;

/// One row in a car list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// a folder id, or a song's id joined to its folder with [`SEP`] (see [`play_id`])
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// the song whose cover stands for the row
    pub cover: Option<String>,
    pub playable: bool,
    /// songs inside a folder
    pub count: Option<usize>,
}

/// Song ids are hex, so this never appears in one.
const SEP: char = '@';

/// A folder of the browse tree.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Songs,
    Albums,
    Album(String),
    Artists,
    Artist(String),
    /// the user's playlists (the Android side adds Liked, Recently added and Recently played on top)
    Lists,
    Liked,
    Added,
    Played,
    Playlist(i64),
}

impl Node {
    pub fn parse(id: &str) -> Option<Node> {
        Some(match id {
            "songs" => Node::Songs,
            "albums" => Node::Albums,
            "artists" => Node::Artists,
            "lists" => Node::Lists,
            "liked" => Node::Liked,
            "added" => Node::Added,
            "played" => Node::Played,
            _ => {
                if let Some(a) = id.strip_prefix("album:") {
                    Node::Album(a.to_string())
                } else if let Some(a) = id.strip_prefix("artist:") {
                    Node::Artist(a.to_string())
                } else if let Some(n) = id.strip_prefix("pl:") {
                    Node::Playlist(n.parse().ok()?)
                } else {
                    return None;
                }
            }
        })
    }
}

/// The id of a playable row: the song and the folder it was picked in (that folder becomes the queue).
pub fn play_id(song: &str, folder: &str) -> String {
    format!("{song}{SEP}{folder}")
}

/// Splits a playable row's id into (song, folder).
pub fn split_play_id(id: &str) -> Option<(&str, &str)> {
    id.split_once(SEP).filter(|(s, f)| !s.is_empty() && !f.is_empty())
}

fn fold(s: &str) -> String {
    s.to_lowercase()
}

fn song_row(s: &SongDto, folder: &str) -> Item {
    Item { id: play_id(&s.id, folder), title: s.t.clone(), subtitle: s.a.clone(), cover: Some(s.id.clone()), playable: true, count: None }
}

/// All the albums (named ones), by name; the subtitle is the artist when they all share one.
fn albums(songs: &[SongDto]) -> Vec<Item> {
    let mut by: BTreeMap<String, (String, Vec<&SongDto>)> = BTreeMap::new();
    for s in songs.iter().filter(|s| !s.b.trim().is_empty()) {
        by.entry(fold(&s.b)).or_insert_with(|| (s.b.clone(), Vec::new())).1.push(s);
    }
    by.into_values().map(|(name, list)| {
        let first = list[0];
        let same = list.iter().all(|s| s.a == first.a);
        Item {
            id: format!("album:{name}"),
            title: name,
            subtitle: if same { first.a.clone() } else { String::new() },
            cover: Some(first.id.clone()),
            playable: false,
            count: Some(list.len()),
        }
    }).collect()
}

fn artists(songs: &[SongDto]) -> Vec<Item> {
    let mut by: BTreeMap<String, (String, Vec<&SongDto>)> = BTreeMap::new();
    for s in songs.iter().filter(|s| !s.a.trim().is_empty()) {
        by.entry(fold(&s.a)).or_insert_with(|| (s.a.clone(), Vec::new())).1.push(s);
    }
    by.into_values().map(|(name, list)| Item {
        id: format!("artist:{name}"),
        title: name,
        subtitle: String::new(),
        cover: Some(list[0].id.clone()),
        playable: false,
        count: Some(list.len()),
    }).collect()
}

/// The songs of a folder, in the order they are listed and queued.
fn songs_of<'a>(node: &Node, lib: &'a LibraryDto, db: &Db) -> Vec<&'a SongDto> {
    // hidden songs stay playable from Liked songs and playlists, as in the app
    let known = || -> HashMap<&str, &SongDto> {
        lib.songs.iter().chain(lib.hidden.iter()).map(|s| (s.id.as_str(), s)).collect()
    };
    let pick = |ids: Vec<String>| -> Vec<&'a SongDto> {
        let k = known();
        ids.iter().filter_map(|id| k.get(id.as_str()).copied()).collect()
    };
    match node {
        Node::Songs => {
            let mut v: Vec<&SongDto> = lib.songs.iter().collect();
            v.sort_by_cached_key(|s| (fold(&s.t), fold(&s.a)));
            v
        }
        Node::Album(name) => {
            let f = fold(name);
            let mut v: Vec<&SongDto> = lib.songs.iter().filter(|s| fold(&s.b) == f).collect();
            v.sort_by_cached_key(|s| (s.n, fold(&s.t)));
            v
        }
        Node::Artist(name) => {
            let f = fold(name);
            // library order: by album, then track
            lib.songs.iter().filter(|s| fold(&s.a) == f).collect()
        }
        Node::Added => {
            let mut v: Vec<&SongDto> = lib.songs.iter().collect();
            v.sort_by(|x, y| y.ad.cmp(&x.ad));
            v.truncate(RECENT);
            v
        }
        Node::Played => pick(db.recent_song_ids(RECENT).unwrap_or_default()),
        Node::Liked => pick(db.favorites().unwrap_or_default().into_iter().map(|f| f.song_id).collect()),
        Node::Playlist(id) => pick(db.playlist_items(*id).unwrap_or_default().into_iter().map(|i| i.song_id).collect()),
        Node::Albums | Node::Artists | Node::Lists => Vec::new(),
    }
}

/// The rows of folder `id`; `None` for an unknown folder.
pub fn children(id: &str, lib: &LibraryDto, db: &Db) -> Option<Vec<Item>> {
    let node = Node::parse(id)?;
    Some(match node {
        Node::Albums => albums(&lib.songs),
        Node::Artists => artists(&lib.songs),
        Node::Lists => db.playlists().unwrap_or_default().into_iter().map(|p| Item {
            id: format!("pl:{}", p.id),
            title: p.name,
            subtitle: String::new(),
            cover: None,
            playable: false,
            count: Some(p.count),
        }).collect(),
        _ => songs_of(&node, lib, db).into_iter().map(|s| song_row(s, id)).collect(),
    })
}

/// The queue for a song picked in a car list: its folder, starting at that song.
pub fn queue_for(play: &str, lib: &LibraryDto, db: &Db) -> Option<(Vec<String>, usize)> {
    let (song, folder) = split_play_id(play)?;
    let node = Node::parse(folder)?;
    let ids: Vec<String> = songs_of(&node, lib, db).into_iter().map(|s| s.id.clone()).collect();
    match ids.iter().position(|x| x == song) {
        Some(at) => Some((ids, at)),
        // the folder changed since the car listed it: play the song on its own
        None if lib.songs.iter().chain(lib.hidden.iter()).any(|s| s.id == song) => Some((vec![song.to_string()], 0)),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, t: &str, a: &str, b: &str, n: u32, ad: i64) -> SongDto {
        SongDto {
            id: id.into(), t: t.into(), a: a.into(), b: b.into(), n, s: 200.0, c: String::new(), f: String::new(),
            br: 320, z: 1, pc: 0, r: 1, p: String::new(), st: 0, av: true, ad, mc: None,
        }
    }

    fn lib(songs: Vec<SongDto>, hidden: Vec<SongDto>) -> LibraryDto {
        LibraryDto { roots: vec![], songs, hidden, scanned_at: None, ffmpeg: false, merge: true, dups: vec![], copies: vec![] }
    }

    fn sample() -> LibraryDto {
        lib(
            vec![
                song("a1", "晴天", "周杰伦", "叶惠美", 2, 30),
                song("a2", "以父之名", "周杰伦", "叶惠美", 1, 10),
                song("b1", "Hello", "Adele", "25", 1, 20),
                song("c1", "Loose", "Nobody", "", 0, 5),
            ],
            vec![song("h1", "Hidden", "周杰伦", "叶惠美", 3, 40)],
        )
    }

    #[test]
    fn folder_ids_parse() {
        assert_eq!(Node::parse("songs"), Some(Node::Songs));
        assert_eq!(Node::parse("album:叶惠美"), Some(Node::Album("叶惠美".into())));
        assert_eq!(Node::parse("artist:a:b"), Some(Node::Artist("a:b".into())));
        assert_eq!(Node::parse("pl:7"), Some(Node::Playlist(7)));
        assert_eq!(Node::parse("pl:x"), None);
        assert_eq!(Node::parse("root"), None);
    }

    #[test]
    fn play_ids_round_trip_with_any_folder_name() {
        let id = play_id("0123abcd", "album:AC/DC @ Live");
        assert_eq!(split_play_id(&id), Some(("0123abcd", "album:AC/DC @ Live")));
        assert_eq!(split_play_id("songs"), None);
        assert_eq!(split_play_id("@songs"), None);
    }

    #[test]
    fn albums_and_artists_group_visible_songs() {
        let l = sample();
        let db = Db::open_in_memory().unwrap();
        let al = children("albums", &l, &db).unwrap();
        assert_eq!(al.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["25", "叶惠美"]);
        assert_eq!(al[1].count, Some(2)); // the hidden song is left out
        assert_eq!(al[1].subtitle, "周杰伦");
        assert!(!al[1].playable);
        let ar = children("artists", &l, &db).unwrap();
        assert_eq!(ar.iter().map(|i| (i.title.as_str(), i.count)).collect::<Vec<_>>(),
            [("Adele", Some(1)), ("Nobody", Some(1)), ("周杰伦", Some(2))]);
    }

    #[test]
    fn album_plays_in_track_order_from_the_picked_song() {
        let l = sample();
        let db = Db::open_in_memory().unwrap();
        let rows = children("album:叶惠美", &l, &db).unwrap();
        assert_eq!(rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["以父之名", "晴天"]);
        assert!(rows[1].playable);
        let (ids, at) = queue_for(&rows[1].id, &l, &db).unwrap();
        assert_eq!(ids, ["a2", "a1"]);
        assert_eq!(at, 1);
    }

    #[test]
    fn recently_added_is_newest_first() {
        let l = sample();
        let db = Db::open_in_memory().unwrap();
        let rows = children("added", &l, &db).unwrap();
        assert_eq!(rows.iter().map(|r| r.cover.clone().unwrap()).collect::<Vec<_>>(), ["a1", "b1", "a2", "c1"]);
    }

    #[test]
    fn a_song_gone_from_its_folder_still_plays_alone() {
        let l = sample();
        let db = Db::open_in_memory().unwrap();
        assert_eq!(queue_for(&play_id("b1", "album:Gone"), &l, &db), Some((vec!["b1".to_string()], 0)));
        assert_eq!(queue_for(&play_id("zz", "songs"), &l, &db), None);
        assert_eq!(children("nope", &l, &db), None);
    }
}
