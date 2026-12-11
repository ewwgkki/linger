//! Phone updates: picks the newest Android release from GitHub's release list.
//! Android releases are tagged `android-v<version>` and carry one signed `.apk`; desktop
//! releases (`v<version>`) hold the release notes. Pure, so it is tested on any machine.

use serde::Deserialize;

pub const RELEASES_URL: &str = "https://api.github.com/repos/ewwgkki/linger/releases?per_page=30";
const TAG_PREFIX: &str = "android-v";
/// The APK is only fetched from GitHub (it redirects to its own download hosts).
const DOWNLOAD_PREFIX: &str = "https://github.com/ewwgkki/linger/releases/download/";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub version: String,
    pub notes: String,
    pub url: String,
    pub size: u64,
}

pub fn parse_version(v: &str) -> Option<(u64, u64, u64)> {
    let core = v.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

/// The newest published Android release that is newer than `current` and has an APK.
/// Its notes come from the desktop release of the same version when there is one (that is where
/// the change list is written), else from the Android release itself.
pub fn pick(releases_json: &str, current: &str) -> Result<Option<Found>, serde_json::Error> {
    let releases: Vec<Release> = serde_json::from_str(releases_json)?;
    let best = releases
        .iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            let version = r.tag_name.strip_prefix(TAG_PREFIX)?;
            let v = parse_version(version)?;
            let apk = r.assets.iter().find(|a| {
                a.name.to_ascii_lowercase().ends_with(".apk") && a.size > 0 && a.browser_download_url.starts_with(DOWNLOAD_PREFIX)
            })?;
            Some((v, version, r, apk))
        })
        .max_by_key(|(v, ..)| *v);
    let Some((_, version, release, apk)) = best else { return Ok(None) };
    if !is_newer(version, current) {
        return Ok(None);
    }
    let desktop = releases.iter().find(|r| !r.draft && r.tag_name == format!("v{version}"));
    let notes = desktop
        .and_then(|r| r.body.as_deref())
        .filter(|b| !b.trim().is_empty())
        .or(release.body.as_deref())
        .unwrap_or("")
        .replace("\r\n", "\n")
        .trim()
        .to_string();
    Ok(Some(Found { version: version.to_string(), notes, url: apk.browser_download_url.clone(), size: apk.size }))
}

/// A downloaded APK: the right size and a zip file.
pub fn looks_like_apk(head: &[u8], len: u64, expected: u64) -> bool {
    len == expected && head.starts_with(b"PK\x03\x04")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[
      {"tag_name":"v0.9.9","draft":false,"prerelease":false,"body":"Desktop notes\r\n- one","assets":[{"name":"Linger-Setup.exe","size":5,"browser_download_url":"https://github.com/ewwgkki/linger/releases/download/v0.9.9/Linger-Setup.exe"}]},
      {"tag_name":"android-v0.9.9","draft":false,"prerelease":false,"body":"Linger 0.9.9 for Android","assets":[{"name":"Linger-0.9.9-arm64.apk","size":26000000,"browser_download_url":"https://github.com/ewwgkki/linger/releases/download/android-v0.9.9/Linger-0.9.9-arm64.apk"}]},
      {"tag_name":"android-v1.0.0","draft":true,"prerelease":false,"body":"","assets":[{"name":"Linger-1.0.0-arm64.apk","size":1,"browser_download_url":"https://github.com/ewwgkki/linger/releases/download/android-v1.0.0/x.apk"}]},
      {"tag_name":"android-v0.9.8","draft":false,"prerelease":false,"body":null,"assets":[{"name":"Linger-0.9.8-arm64.apk","size":26050492,"browser_download_url":"https://github.com/ewwgkki/linger/releases/download/android-v0.9.8/Linger-0.9.8-arm64.apk"}]}
    ]"#;

    #[test]
    fn picks_newest_android_release_with_desktop_notes() {
        let f = pick(LIST, "0.9.8").unwrap().unwrap();
        assert_eq!(f.version, "0.9.9");
        assert_eq!(f.size, 26000000);
        assert!(f.url.ends_with("/android-v0.9.9/Linger-0.9.9-arm64.apk"));
        assert_eq!(f.notes, "Desktop notes\n- one");
    }

    #[test]
    fn nothing_when_up_to_date() {
        assert_eq!(pick(LIST, "0.9.9").unwrap(), None);
        assert_eq!(pick(LIST, "1.2.0").unwrap(), None);
        assert_eq!(pick("[]", "0.1.0").unwrap(), None);
    }

    #[test]
    fn falls_back_to_android_notes_and_skips_foreign_urls() {
        let list = r#"[
          {"tag_name":"android-v0.10.0","assets":[{"name":"a.apk","size":3,"browser_download_url":"https://evil.example/a.apk"}]},
          {"tag_name":"android-v0.9.9","body":"Phone notes","assets":[{"name":"Linger.APK","size":3,"browser_download_url":"https://github.com/ewwgkki/linger/releases/download/android-v0.9.9/Linger.APK"}]}
        ]"#;
        let f = pick(list, "0.9.8").unwrap().unwrap();
        assert_eq!(f.version, "0.9.9");
        assert_eq!(f.notes, "Phone notes");
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(!is_newer("0.9.8", "0.9.8"));
        assert!(!is_newer("junk", "0.9.8"));
    }

    #[test]
    fn apk_check() {
        assert!(looks_like_apk(b"PK\x03\x04rest", 10, 10));
        assert!(!looks_like_apk(b"PK\x03\x04rest", 9, 10));
        assert!(!looks_like_apk(b"<html>", 10, 10));
    }
}
