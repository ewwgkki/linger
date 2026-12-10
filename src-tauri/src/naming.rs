//! Works out whether "A - B" file names mean "artist - title" or "title - artist".
//!
//! The order is decided from the file's tags, the rest of the library and its folder.
//! Music files are never changed.

use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use crate::text::{clean_tag, is_unknown};

/// How many decided songs a folder needs before it can overrule a song's own tags.
const FOLDER_MIN_VOTES: usize = 5;
const FOLDER_MIN_SHARE: f64 = 0.8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameInput {
    pub root_id: i64,
    pub rel: String,
    pub tag_title: String,
    pub tag_artist: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    ArtistFirst,
    TitleFirst,
}

impl Order {
    fn flipped(self) -> Order {
        match self {
            Order::ArtistFirst => Order::TitleFirst,
            Order::TitleFirst => Order::ArtistFirst,
        }
    }
}

struct Parsed {
    folder: (i64, String),
    left: String,
    right: String,
    tight: bool,
    tag_title: Option<String>,
    tag_artist: Option<String>,
    claim: Option<Order>,
    /// The order one tag points to when the tags do not match both halves (see [`hint`]).
    hint: Option<Order>,
}

impl Parsed {
    fn artist_side(&self, order: Order) -> &str {
        match order {
            Order::ArtistFirst => &self.left,
            Order::TitleFirst => &self.right,
        }
    }
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).expect("valid regex"))
}

/// Compares names leniently: case, punctuation and traditional/simplified Chinese are ignored.
fn key(s: &str) -> String {
    fast2s::convert(s).chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn same(a: &str, b: &str) -> bool {
    let (a, b) = (key(a), key(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a == b || (a.chars().count().min(b.chars().count()) >= 4 && (a.contains(&b) || b.contains(&a)))
}

/// [`same`], or one name starting with the other ("陈一发" / "陈一发儿", "童话镇" / "童话镇 (Live)").
fn near(a: &str, b: &str) -> bool {
    if same(a, b) {
        return true;
    }
    let (a, b) = (key(a), key(b));
    let (short, long) = if a.chars().count() <= b.chars().count() { (a, b) } else { (b, a) };
    short.chars().count() >= 2 && long.starts_with(&short)
}

/// The order one matching tag points to, when the tags do not match both halves of the name:
/// "少年錦時 - 趙雷" with title "少年锦时" and an artist tag that names someone else.
/// A tag that holds the whole name ("A - B" as the title) says nothing and is ignored.
fn hint(left: &str, right: &str, title: Option<&str>, artist: Option<&str>) -> Option<Order> {
    let whole = |tag: &str| {
        let k = key(tag);
        k.contains(&key(left)) && k.contains(&key(right))
    };
    let title = title.filter(|t| !whole(t));
    let artist = artist.filter(|a| !whole(a));
    let m = |side: &str, tag: Option<&str>| tag.is_some_and(|t| near(side, t));
    let title_first = m(left, title) || m(right, artist);
    let artist_first = m(left, artist) || m(right, title);
    match (title_first, artist_first) {
        (true, false) => Some(Order::TitleFirst),
        (false, true) => Some(Order::ArtistFirst),
        _ => None,
    }
}

fn usable(tag: &str) -> Option<String> {
    static JUNK: OnceLock<Regex> = OnceLock::new();
    let t = clean_tag(tag);
    let t = t.trim();
    let junk = re(&JUNK, r"(?i)^(track\s*\d*|artist|title|www\..*|.*\.(com|cn|net|org)\b.*)$");
    (!t.is_empty() && !is_unknown(t) && !junk.is_match(t)).then(|| t.to_string())
}

/// An artist tag that names a collection or a category rather than a singer, as left behind by
/// compilations ripped from the web: "016英文抒情老歌", "经典老歌", "华语金曲合集", "Various Artists".
fn category_label(tag: &str) -> bool {
    static WORDS: OnceLock<Regex> = OnceLock::new();
    static NUMBERED: OnceLock<Regex> = OnceLock::new();
    let s = fast2s::convert(tag);
    let s = s.trim();
    re(&WORDS, r"(?i)老歌|抒情|金曲|经典|精选|合集|合辑|串烧|热歌|新歌|好歌|歌曲|排行|榜单|车载|发烧|无损|大全|必听|歌单|主题曲|插曲|^群星$|^various( artists)?$|^va$|^v\.a\.?$")
        .is_match(s)
        // a track or disc number glued to the front: "016英文抒情老歌"
        || re(&NUMBERED, r"^\d{2,}\p{Han}").is_match(s)
}

/// A title tag that holds a half of the file name with extra words around it: a film or show it
/// came from ("電影主題曲-新娘百分百-She 1"), a track number or a copy number.
fn noisy_title(title: &str, halves: [&str; 2]) -> bool {
    static NOISE: OnceLock<Regex> = OnceLock::new();
    let k = key(title);
    let holds = halves.iter().any(|h| {
        let h = key(h);
        long_enough(&h) && k != h && k.contains(&h)
    });
    holds
        && re(&NOISE, r"(?i)主题曲|插曲|片头曲|片尾曲|电影|电视剧|原声|\bost\b|\bbgm\b|\s\d{1,3}$|^\d{1,3}[\s._-]")
            .is_match(&fast2s::convert(title))
}

/// Two Chinese characters, or three other letters, before a name counts as found inside another.
fn long_enough(k: &str) -> bool {
    let n = k.chars().count();
    n >= 3 || (n == 2 && k.chars().all(|c| !c.is_ascii()))
}

fn usable_artist(tag: &str) -> Option<String> {
    usable(tag).filter(|a| !category_label(a))
}

fn artist_parts(s: &str) -> impl Iterator<Item = &str> {
    s.split(['/', ',', ';', '&', '、']).map(str::trim).filter(|p| !p.is_empty())
}

fn parse(n: &NameInput) -> Option<Parsed> {
    static NUM: OnceLock<Regex> = OnceLock::new();
    static SPACED: OnceLock<Regex> = OnceLock::new();
    static TIGHT: OnceLock<Regex> = OnceLock::new();
    let rel = crate::text::file_text(&n.rel);
    let (dir, file) = rel.rsplit_once('/').unwrap_or(("", rel.as_ref()));
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let plain = re(&NUM, r"^\d{1,3}[\s._-]+").replace(stem, "");
    let title = usable(&n.tag_title);
    let artist = usable_artist(&n.tag_artist);
    let claim_for = |l: &str, r: &str| match (&title, &artist) {
        (Some(t), Some(a)) if near(l, a) && near(r, t) && !(near(l, t) && near(r, a)) => Some(Order::ArtistFirst),
        (Some(t), Some(a)) if near(l, t) && near(r, a) && !(near(l, a) && near(r, t)) => Some(Order::TitleFirst),
        _ => None,
    };
    let (left, right, tight) = if let Some(m) = re(&SPACED, r"^(.+?)\s+-\s+(.+)$").captures(&plain) {
        (m[1].trim().to_string(), m[2].trim().to_string(), false)
    } else {
        let m = re(&TIGHT, r"^(.+?)-(.+)$").captures(&plain)?;
        let (l, r) = (m[1].trim().to_string(), m[2].trim().to_string());
        // "Jay-Z" and similar names only split when the tags confirm both halves
        claim_for(&l, &r)?;
        (l, r, true)
    };
    if left.is_empty() || right.is_empty() || is_unknown(&left) || is_unknown(&right) {
        return None;
    }
    let claim = claim_for(&left, &right);
    let hint = if claim.is_none() { hint(&left, &right, title.as_deref(), artist.as_deref()) } else { None };
    Some(Parsed { folder: (n.root_id, dir.to_string()), left, right, tight, tag_title: title, tag_artist: artist, claim, hint })
}

/// "Wiz Khalifa&Charlie Puth": several names, at least one of more than one word. Single words
/// joined by "&" ("Love & Hate") are as likely a title, so they do not count. "A feat. B" counts.
fn looks_like_artists(s: &str) -> bool {
    static FEAT: OnceLock<Regex> = OnceLock::new();
    let parts: Vec<&str> = artist_parts(s).collect();
    (parts.len() >= 2 && parts.iter().any(|p| p.split_whitespace().count() >= 2))
        || re(&FEAT, r"(?i)\s(feat\.?|ft\.)\s").is_match(s)
}

fn known_artists(inputs: &[NameInput], parsed: &[Option<Parsed>]) -> HashMap<String, HashSet<usize>> {
    let mut seen: HashMap<String, HashSet<usize>> = HashMap::new();
    for (i, n) in inputs.iter().enumerate() {
        if let Some(a) = usable_artist(&n.tag_artist) {
            for part in artist_parts(&a) {
                seen.entry(key(part)).or_default().insert(i);
            }
        }
        if let Some(p) = &parsed[i] {
            if let Some(order) = p.claim {
                seen.entry(key(p.artist_side(order))).or_default().insert(i);
            }
        }
    }
    seen.remove("");
    seen
}

fn output(p: &Parsed, order: Order) -> (String, String) {
    let (title, mut artist) = match order {
        Order::ArtistFirst => (p.right.clone(), p.left.clone()),
        Order::TitleFirst => (p.left.clone(), p.right.clone()),
    };
    if let Some(tag) = &p.tag_artist {
        // a file name cannot hold "/", so the tag has the full artist credit
        let single = artist_parts(&artist).count() == 1;
        let fuller = order == Order::TitleFirst && single && tag.contains('/') && artist_parts(tag).any(|x| same(x, &artist));
        if (p.tight && same(tag, &artist)) || fuller {
            artist = tag.clone();
        }
    }
    (title, artist)
}

/// The (title, artist) of each song named "A - B"; `None` for every other song.
pub fn resolve(inputs: &[NameInput]) -> Vec<Option<(String, String)>> {
    let parsed: Vec<Option<Parsed>> = inputs.iter().map(parse).collect();
    let artists = known_artists(inputs, &parsed);
    let others = |name: &str, i: usize| artists.get(&key(name)).map_or(0, |s| s.len() - usize::from(s.contains(&i)));

    let mut decided: Vec<Option<Order>> = vec![None; parsed.len()];
    let mut votes: HashMap<&(i64, String), (usize, usize)> = HashMap::new();
    for (i, p) in parsed.iter().enumerate() {
        let Some(p) = p else { continue };
        let Some(claim) = p.claim else { continue };
        let claimed = others(p.artist_side(claim), i);
        let opposite = others(p.artist_side(claim.flipped()), i);
        let order = if claimed >= 1 && claimed >= opposite {
            claim
        } else if opposite >= 2 && claimed == 0 {
            claim.flipped()
        } else {
            continue;
        };
        decided[i] = Some(order);
        let v = votes.entry(&p.folder).or_default();
        if order == Order::TitleFirst { v.0 += 1 } else { v.1 += 1 }
    }

    parsed
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let p = p.as_ref()?;
            if let (None, None, Some(t), Some(a)) = (p.claim, p.hint, &p.tag_title, &p.tag_artist) {
                // the tags name the song and the file name matches neither: the tags win,
                // unless the title is the file name's with junk around it
                if !noisy_title(t, [&p.left, &p.right]) {
                    return Some((t.clone(), a.clone()));
                }
            }
            let (title_votes, artist_votes) = votes.get(&p.folder).copied().unwrap_or((0, 0));
            let order = decided[i].unwrap_or_else(|| {
                // with no clue at all a file name reads "Title - Artist"
                let majority = if artist_votes > title_votes { Order::ArtistFirst } else { Order::TitleFirst };
                let total = title_votes + artist_votes;
                let share = title_votes.max(artist_votes) as f64 / total.max(1) as f64;
                let folder_sure = total >= FOLDER_MIN_VOTES && share >= FOLDER_MIN_SHARE;
                match p.claim {
                    // "A - B - C" has no clear pair, so it keeps the long-standing reading
                    None if p.right.contains(" - ") => Order::ArtistFirst,
                    None if folder_sure => majority,
                    // one of the song's own tags matches one half of the name
                    None if p.hint.is_some() => p.hint.unwrap_or(Order::ArtistFirst),
                    // no tags and a mixed folder: an artist known from other songs, then an artist list
                    None => {
                        let known = |side: &str| artist_parts(side).any(|x| others(x, i) > 0);
                        match (known(&p.left), known(&p.right)) {
                            (true, false) => Order::ArtistFirst,
                            (false, true) => Order::TitleFirst,
                            _ => match (looks_like_artists(&p.left), looks_like_artists(&p.right)) {
                                (true, false) => Order::ArtistFirst,
                                (false, true) => Order::TitleFirst,
                                _ => majority,
                            },
                        }
                    }
                    Some(claim) => {
                        if folder_sure { majority } else { claim }
                    }
                }
            });
            Some(output(p, order))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(rel: &str, title: &str, artist: &str) -> NameInput {
        NameInput { root_id: 1, rel: rel.into(), tag_title: title.into(), tag_artist: artist.into() }
    }
    fn pair(t: &str, a: &str) -> Option<(String, String)> {
        Some((t.into(), a.into()))
    }

    #[test]
    fn tags_decide_either_order() {
        let r = resolve(&[
            n("x/Beyond - Sea.mp3", "Sea", "Beyond"),
            n("x/Beyond - Sky.mp3", "Sky", "Beyond"),
            n("y/Shake It Off - Taylor Swift.mp3", "Shake It Off", "Taylor Swift"),
            n("z/Taylor Swift - Style.mp3", "Style", "Taylor Swift"),
        ]);
        assert_eq!(r[0], pair("Sea", "Beyond"));
        assert_eq!(r[2], pair("Shake It Off", "Taylor Swift"));
        assert_eq!(r[3], pair("Style", "Taylor Swift"));
    }

    #[test]
    fn a_swapped_tag_loses_to_the_rest_of_the_library() {
        let r = resolve(&[
            n("a/Avril Lavigne - Runaway.wma", "Avril Lavigne", "Runaway"),
            n("b/Avril Lavigne - Complicated.mp3", "Complicated", "Avril Lavigne"),
            n("c/Avril Lavigne - Innocence.mp3", "Innocence", "Avril Lavigne"),
        ]);
        assert_eq!(r[0], pair("Runaway", "Avril Lavigne"));
    }

    #[test]
    fn a_strong_folder_overrules_a_lone_swapped_tag() {
        let mut v: Vec<NameInput> = (0..6)
            .flat_map(|i| {
                let a = format!("Singer{i}");
                [n(&format!("k/Song{i} - {a}.mp3"), &format!("Song{i}"), &a), n(&format!("o/{a} - Other{i}.mp3"), &format!("Other{i}"), &a)]
            })
            .collect();
        v.retain(|x| x.rel.starts_with("k/"));
        v.extend((0..6).map(|i| n(&format!("o/Singer{i} - Other{i}.mp3"), &format!("Other{i}"), &format!("Singer{i}"))));
        v.push(n("k/半夏 - 徐颢菲.mp3", "徐颢菲", "半夏－"));
        assert_eq!(resolve(&v).last().unwrap(), &pair("半夏", "徐颢菲"));
    }

    #[test]
    fn untagged_songs_in_a_mixed_folder_use_other_clues() {
        // half "title - artist", half "artist - title"
        let mut v = vec![
            n("New/Shutterbug - Glenna.mp3", "Shutterbug", "Glenna"),
            n("New/Held - Lua da Vida.m4a", "Held", "Lua da Vida"),
            n("New/Green Day - 21 Guns.mp3", "21 Guns", "Green Day"),
            n("New/Oasis - Wonderwall.mp3", "Wonderwall", "Oasis"),
            n("Other/Adele - Hello.mp3", "Hello", "Adele"),
            n("Other/Glenna - Fly.mp3", "Fly", "Glenna"),
            n("Other/Green Day - Basket Case.mp3", "Basket Case", "Green Day"),
            n("Other/Oasis - Stop.mp3", "Stop", "Oasis"),
        ];
        v.push(n("New/See You Again - Wiz Khalifa&Charlie Puth.mp3", "", ""));
        v.push(n("New/Rain - Adele.mp3", "", ""));
        v.push(n("New/Love & Hate - Nobody Known.mp3", "", ""));
        let r = resolve(&v);
        assert_eq!(r[8], pair("See You Again", "Wiz Khalifa&Charlie Puth"), "an artist list");
        assert_eq!(r[9], pair("Rain", "Adele"), "an artist from other songs");
        assert_eq!(r[10].as_ref().map(|x| x.0.as_str()).is_some(), true, "still read either way");
    }

    #[test]
    fn untagged_songs_read_title_first() {
        let mut v: Vec<NameInput> = (0..3).map(|i| n(&format!("k/T{i}x - Singer.mp3"), &format!("T{i}x"), "Singer")).collect();
        v.push(n("k/海浪 - 黄品源.mp3", "Track 04", "www.example.cn"));
        v.push(n("other/黄品源 - 海浪.mp3", "", ""));
        let r = resolve(&v);
        assert_eq!(r[3], pair("海浪", "黄品源"));
        assert_eq!(r[4], pair("黄品源", "海浪"), "no clue at all: the name reads title - artist");
    }

    #[test]
    fn hyphens_inside_names_are_kept() {
        let r = resolve(&[
            n("Rihanna feat. Jay-Z - Umbrella.mp3", "", ""),
            n("Believer-ImagineDragons.mp3", "Believer", "Imagine Dragons"),
            n("Jay-Z.mp3", "Song", "Other"),
        ]);
        assert_eq!(r[0], pair("Umbrella", "Rihanna feat. Jay-Z"));
        assert_eq!(r[1], pair("Believer", "Imagine Dragons"));
        assert_eq!(r[2], None);
    }

    #[test]
    fn title_first_keeps_the_full_artist_credit() {
        let r = resolve(&[
            n("e/Baby - Justin Bieber.mp3", "Baby", "Justin Bieber/Ludacris"),
            n("f/Justin Bieber - Sorry.mp3", "Sorry", "Justin Bieber"),
        ]);
        assert_eq!(r[0], pair("Baby", "Justin Bieber/Ludacris"));
    }

    #[test]
    fn a_name_with_two_dashes_ignores_the_folder() {
        let mut v: Vec<NameInput> = (0..6).map(|i| n(&format!("k/Song{i} - Singer.mp3"), &format!("Song{i}"), "Singer")).collect();
        v.push(n("k/蔡淳佳 - 南屏晚钟 - 有一天我会.mp3", "", ""));
        assert_eq!(resolve(&v).last().unwrap(), &pair("南屏晚钟 - 有一天我会", "蔡淳佳"));
    }

    #[test]
    fn an_artist_list_in_the_file_name_is_kept() {
        let r = resolve(&[
            n("k/梦 - 青木月光,初音ミク.mp3", "梦", "青木月光/初音ミク"),
            n("o/初音ミク - 歌.mp3", "歌", "初音ミク"),
        ]);
        assert_eq!(r[0], pair("梦", "青木月光,初音ミク"));
    }

    #[test]
    fn title_first_names_with_loosely_matching_tags() {
        // one song per artist, so the library cannot help; the song's own tags must
        let v = vec![
            n("Music/Beyond - 海阔天空.mp3", "海阔天空", "Beyond"),
            n("Music/少年錦時 - 趙雷.mp3", "少年锦时", "赵雷"),
            n("Music/童话镇 - 陈一发.mp3", "童话镇", "陈一发儿"),
            n("Music/我真的需要 - 鲍家街43号.mp3", "我真的需要", ""),
            n("Music/道别是一件难事 - 上海彩虹室内合唱团.mp3", "道别是一件难事", "上海彩虹室内合唱团"),
            n("Music/起风了 (Live) - 周深.mp3", "", "周深"),
            n("Music/王菲 - 红豆.mp3", "红豆 (Live)", "Faye Wong"),
        ];
        let r = resolve(&v);
        assert_eq!(r[0], pair("海阔天空", "Beyond"));
        assert_eq!(r[1], pair("少年錦時", "趙雷"), "traditional and simplified Chinese");
        assert_eq!(r[2], pair("童话镇", "陈一发"), "a tag that starts with the name");
        assert_eq!(r[3], pair("我真的需要", "鲍家街43号"), "only the title tag");
        assert_eq!(r[4], pair("道别是一件难事", "上海彩虹室内合唱团"));
        assert_eq!(r[5], pair("起风了 (Live)", "周深"), "only the artist tag");
        assert_eq!(r[6], pair("红豆", "王菲"), "only the title tag, artist first");
    }

    #[test]
    fn tags_that_match_neither_half_win() {
        let r = resolve(&[n("x/红豆 - 王菲.mp3", "Red Beans", "Faye Wong")]);
        assert_eq!(r[0], pair("Red Beans", "Faye Wong"));
    }

    #[test]
    fn a_tag_holding_the_whole_name_is_no_clue() {
        let r = resolve(&[n("x/Adele - Hello.mp3", "Adele - Hello", ""), n("y/Hello - Adele.mp3", "Hello - Adele", "")]);
        assert_eq!(r[0], pair("Adele", "Hello"), "no clue at all: the name reads title - artist");
        assert_eq!(r[1], pair("Hello", "Adele"));
    }

    #[test]
    fn junk_tags_lose_to_a_clean_file_name() {
        let r = resolve(&[
            n("Kai/She - Elvis Costello.mp3", "電影主題曲-新娘百分百-She 1", "016英文抒情老歌"),
            n("Kai/Yesterday Once More - Carpenters.mp3", "Yesterday Once More", "经典老歌"),
            n("Kai/晴天 - 周杰伦.mp3", "晴天", "华语金曲合集"),
            n("Kai/Hello - Adele.mp3", "02 Hello", "Various Artists"),
            n("Kai2/She - Elvis Costello.mp3", "電影主題曲-新娘百分百-She 1", "Someone Else"),
        ]);
        assert_eq!(r[0], pair("She", "Elvis Costello"));
        assert_eq!(r[1], pair("Yesterday Once More", "Carpenters"));
        assert_eq!(r[2], pair("晴天", "周杰伦"));
        assert_eq!(r[3], pair("Hello", "Adele"));
        assert_eq!(r[4], pair("She", "Elvis Costello"), "a noisy title with a stray artist tag");
    }

    #[test]
    fn real_names_are_not_mistaken_for_junk() {
        let r = resolve(&[
            n("x/红豆 - 王菲.mp3", "Red Beans", "Faye Wong"),
            n("x/Song - Band.mp3", "Rubber Soul", "10cc"),
            n("x/Am - Zombie.mp3", "Dreams 2", "The Cranberries"),
            n("x/Lemon - 米津玄師.mp3", "Lemon", "米津玄師"),
            n("x/晴天 - 周杰伦.mp3", "晴天 2", "Someone"),
        ]);
        assert_eq!(r[0], pair("Red Beans", "Faye Wong"));
        assert_eq!(r[1], pair("Rubber Soul", "10cc"));
        assert_eq!(r[2], pair("Dreams 2", "The Cranberries"), "a number alone is no junk without the name inside");
        assert_eq!(r[3], pair("Lemon", "米津玄師"));
        assert_eq!(r[4], pair("晴天", "周杰伦"), "but a copy number around the name is");
        assert!(!category_label("鲍家街43号") && !category_label("2PM") && !category_label("Beyond"));
        assert!(category_label("016英文抒情老歌") && category_label("經典老歌") && category_label("群星"));
    }

    #[test]
    fn names_without_a_pair_are_left_alone() {
        let r = resolve(&[n("281公里.mp3", "", ""), n("x/未知艺术家 - 未知标题.wav", "", ""), n("03 - 晴天.mp3", "晴天", "周杰伦")]);
        assert_eq!(r, vec![None, None, None]);
    }
}
