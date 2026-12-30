<p align="center">
  <img src="assets/logo.png" alt="Linger logo" width="112">
</p>

<h1 align="center">Linger · 余音</h1>

<p align="center">
  <b>Your Music. Your Library. Your Rules.</b>
</p>

<p align="center">
  A beautifully simple, ad-free and account-free music player. Play your own collection from local storage or NAS, with playlists, favorites, and synchronized lyrics.
</p>

<p align="center">
  Available for Windows, macOS and Android.
</p>

<p align="center">
  <a href="https://github.com/ewwgkki/linger/releases/latest/download/Linger-Setup.exe"><b>Download for Windows</b></a>
  ·
  <a href="https://github.com/ewwgkki/linger/releases/latest/download/Linger-macOS-AppleSilicon.dmg"><b>Download for Mac (Apple silicon)</b></a>
  ·
  <a href="https://github.com/ewwgkki/linger/releases/download/android-v0.10.17/Linger-0.10.17.apk"><b>Download for Android</b></a>
  ·
  <a href="https://github.com/ewwgkki/linger/releases">All releases</a>
</p>

<p align="center">
  <img alt="Latest release" src="https://img.shields.io/github/v/release/ewwgkki/linger?label=release">
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-2f6f9f">
  <img alt="macOS 13 or later, Apple silicon" src="https://img.shields.io/badge/macOS-13%2B%20Apple%20silicon-555555">
  <img alt="Android 7 or later" src="https://img.shields.io/badge/Android-7%2B-3d8b5a">
  <img alt="License GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-4c8b6b">
  <a href="https://github.com/sponsors/ewwgkki"><img alt="Sponsor me on GitHub" src="https://img.shields.io/badge/sponsor-%E2%99%A5-c46b6b?logo=githubsponsors&logoColor=white"></a>
</p>

![Fresh theme library](assets/screenshots/fresh-library.png)

**Lyrics that follow the song (Paper theme)**

![Paper theme: full-screen synced lyrics with a spinning record](assets/screenshots/paper-play.webp)

**Shan Shui theme, torn-paper mountains**

![Shan Shui theme library](assets/screenshots/shan-library.webp)

**Dark mode that follows your system**

![Fresh theme in dark mode](assets/screenshots/fresh-dark.png)

**Classic theme**

![Classic theme library](assets/screenshots/classic-library.png)

**Listening recap, kept on your computer**

![Listening recap](assets/screenshots/fresh-recap.png)

**Mini player**

![Mini player](assets/screenshots/mini-player.png)

**Linger on Android**

![Linger on Android: Paper home, Paper library and Fresh home](assets/screenshots/android-themes.png)

![Linger on Android: Record player and Wine lyrics, coloured from the album cover](assets/screenshots/android-player.webp)

![Linger on Android in the Shan Shui theme: home, record player and lyrics](assets/screenshots/android-shan-play.webp)

Five themes to choose from: Paper, Record, Wine, Fresh and Shan Shui (torn-paper mountains). In Record and Wine the player and lyrics pages take their colours from each song's cover.

Screenshots use made-up demo songs.

---

> **Status:** preview, for Windows 10 and 11, and for macOS 13 or later on Apple silicon Macs.

## Why Linger

- **Your files stay untouched.** Linger never changes your music on its own. Its library, playlists and settings live in its own data folder. The one exception is a file-name tidy-up you start yourself: it shows every change first, renames only after you confirm, and can be undone.
- **Built for NAS collections.** Add local disks, mapped drives or network paths such as `\\NAS\music` on Windows or a mounted share under `/Volumes` on Mac. If a NAS goes offline, your songs and playlists are kept and come back when it does.
- **Lyrics that actually scroll.** Linger looks for timed lyrics first, including word-by-word lyrics, and can upgrade plain text to a timed version of the same song.
- **Covers filled in for you.** Songs without artwork get their album cover from NetEase Cloud Music, or from the iTunes Store when NetEase has none. Covers are kept in Linger's own cache, never written into your files.
- **Messy file names are handled.** It reads both `Artist - Title` and `Title - Artist`, and you can swap them for any song in one click.
- **Duplicates merged for you.** The same song in several folders shows once, and Linger plays the best-quality copy. You can review the copies in **Settings > Library**, and no file is ever deleted.
- **No ads, no account, no tracking.** There is no analytics or telemetry. The only network requests are the lyric and cover lookups and update checks described under [Privacy](#privacy).
- **Fits any screen.** On a computer the layout grows with the window. On Android it suits portrait phones, landscape tablets, foldables and wide in-car head units such as 1024×600 and 1920×720, with a side rail and the lyrics beside the record.
- **Interface updates over the air (OTA).** From version 0.10.17, small changes to looks and layout reach Windows, Mac and Android without a new installer or APK. They download in the background and appear the next time you open Linger, and the music keeps playing. Each one is signed, and if it does not start, Linger goes back to the interface that worked.
- **Feels like a real desktop app.** Media keys, the Windows media overlay or Mac Control Center, the system tray or menu bar, in-app updates and picking up where you left off all work out of the box.

## Features

**Library**

- Plays MP3, FLAC, M4A, AAC, WAV, OGG, Opus, WMA, APE and MP2.
- Splits CUE sheets into individual tracks.
- Browse by song, artist, album, folder and quality, with instant search.
- Reads tags and file names, and detects which naming style each folder uses.
- Missing covers are found online, from NetEase Cloud Music first and then the iTunes Store. A match needs the same title, a shared artist and a similar length, so a doubtful one leaves the song without a cover rather than a wrong one. Covers are cached in Linger's own data folder and your music files are never changed. Turn it off in **Settings > General**. If a cover is missing or wrong, right-click a song and choose **Find cover** to pick one yourself; it applies to the whole album and can be undone.
- Hide songs you never want to hear: right-click and choose **Hide from library**. The files stay where they are, and you can bring them back from **Settings > Library**.
- The same song in two folders shows once: Linger plays the best-quality copy and keeps the others as spares. You can review the copies, or turn this off, in **Settings > Library**. No file is deleted.
- Tidy file names to "Title - Artist" from the right-click menu: preview every change, confirm, and undo the last batch from **Settings > Library**. Playlists, likes and lyrics follow the new names.

**Playlists**

- Playlists, Liked Songs and a play queue with Play next and drag-to-reorder.
- Import Spotify playlists from Exportify or a Spotify data export, with a report of any songs not found.
- Export playlists and Liked Songs as standard M3U8 files.
- Automatic daily backups of playlists and Liked Songs, kept in Linger's own data folder. Restore any of them from **Settings > Library**, even on another computer.

**Lyrics**

- Synced line-by-line and karaoke-style word-by-word lyrics, with a full-screen play page.
- Sources: embedded tags, `.lrc` files beside the song, LRCLIB and NetEase Cloud Music.
- Traditional and Simplified Chinese titles match each other, so `花的姿態` finds lyrics for `花的姿态`.
- Translations when the source provides them.
- Manual search with timed results first, or pick your own `.lrc` file. Your choice is remembered.
- Adjust timing in 0.5 second steps when a lyric runs early or late.

**Playback**

- Short fades when pausing, resuming, skipping and seeking, so the sound never cuts abruptly.
- Optional Volume balance keeps songs at a similar loudness without changing your files.
- Optional crossfade of 2 to 12 seconds between songs. Songs from the same album keep their own transitions.
- A mini player: a small always-on-top bar with the song and the play controls.
- A Listening recap with your most played songs, artists and albums, kept on your computer only.
- Reopens with your last song, position and queue, paused and ready.
- Keeps playing after you close the window, from the Windows system tray or the Mac menu bar.
- Can start by itself when you sign in to Windows or your Mac, quietly in the tray or menu bar.
- Works with keyboard media keys, the Windows media overlay and Mac Control Center.

**Look and feel**

- Five themes, Classic, Paper, Fresh, Record and Shan Shui (torn-paper mountains), each with light and dark modes that follow your system.
- Adapts to the screen: on Windows and Mac the interface scales up on large windows; on Android there is a portrait layout for phones and a wide layout for landscape tablets, foldables and car head units (for example 1024×600 or 1920×720), which follows the system's dark mode.
- English and Simplified Chinese. Choose during installation on Windows, or any time in Settings.
- Shortcuts: `L` lyrics, `Q` queue, `/` search, `Ctrl+A` (`⌘A` on Mac) select all, `Esc` close.

## Install on Windows

1. [Download Linger-Setup.exe](https://github.com/ewwgkki/linger/releases/latest/download/Linger-Setup.exe).
2. Run it, then choose a language and an install folder. No administrator rights are needed.
3. Open Linger and add your music folders.

WMA, APE and Opus support is included. The app is not code-signed yet, so Windows may show "Windows protected your PC". Choose **More info**, then **Run anyway**.

Later updates install from **Settings > About**. Linger tells you when a new version is available and never installs it without your click. Small interface updates (looks and layout only, signed) arrive by themselves and appear the next time you open Linger.

## Install on Mac

For Apple silicon Macs (M1 or later) with macOS 13 or later. Intel Macs are not supported yet.

1. [Download Linger-macOS-AppleSilicon.dmg](https://github.com/ewwgkki/linger/releases/latest/download/Linger-macOS-AppleSilicon.dmg).
2. Open it and drag **Linger** into **Applications**.
3. **Important:** the Mac app is not notarized by Apple yet, so macOS blocks it or says it is damaged. Open **Terminal** and run these two commands once. Enter your Mac password when asked:

   ```bash
   sudo xattr -dr com.apple.quarantine /Applications/Linger.app
   open /Applications/Linger.app
   ```

4. To play music from a NAS, first connect to it in Finder (**Go > Connect to Server**), then add the folder under `/Volumes`. Allow access when macOS asks.

WMA, APE and Opus support is included. Later updates install from **Settings > About**, and you don't need to run the commands again. Mac and Windows keep separate libraries and playlists; move playlists between them with a playlist backup file.

## Install on Android

For phones, tablets and in-car Android head units with Android 7 or later (64-bit or 32-bit ARM). On a landscape screen Linger switches to a wide layout with a side rail and the lyrics beside the record.

1. On the phone, [download Linger-0.10.17.apk](https://github.com/ewwgkki/linger/releases/download/android-v0.10.17/Linger-0.10.17.apk).
2. Open it and allow installing apps from your browser or file manager when Android asks.
3. Open Linger and allow access to music. It asks whether to scan the whole phone or only the folders you pick; change this any time in **Settings > Music folders**.

Pick a look in **Settings > Theme**: Paper, Record, Fresh, Wine or Shan Shui. **Play all** on the home page goes straight to the record player, and the repeat button switches between the whole list and one song. Later versions install from **Settings** in the app, over the old version, and keep your playlists. Other Android releases are listed under [All releases](https://github.com/ewwgkki/linger/releases).

## Privacy

- Online lyric lookups send only the song title, artist, album and duration, to LRCLIB and NetEase Cloud Music. NetEase can be turned off in Settings.
- Online cover lookups send only the song title and artist, to NetEase Cloud Music and the iTunes Store. They can be turned off in Settings.
- Update checks contact GitHub. Small interface updates download in the background and appear the next time Linger opens. Automatic checks can be turned off in Settings.
- Your file paths, library, listening history and recap are not uploaded.

Full policy: [PRIVACY.md](PRIVACY.md).

## Support Linger

Linger is free and will stay that way, with no ads and no account. I build it on my own. If it has earned a place on your computer and you'd like to help me keep working on it, you can [sponsor me on GitHub](https://github.com/sponsors/ewwgkki). Thank you.

---

## Build from source

Requirements:

1. Rust (via [rustup](https://rustup.rs/)), MSVC toolchain: `rustup default stable-x86_64-pc-windows-msvc`
2. Visual Studio 2022 Build Tools with the "Desktop development with C++" workload
3. Tauri CLI: `cargo install tauri-cli --version "^2" --locked`
4. WebView2 (preinstalled on Windows 10/11)

```powershell
git clone https://github.com/ewwgkki/linger.git
cd linger
cargo tauri dev      # run in development
cargo tauri build    # build the release
```

On a Mac, install the Xcode Command Line Tools (`xcode-select --install`) instead of steps 2 and 4.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

The Windows installer and the Mac app include FFmpeg under the LGPL, see [third-party notices](THIRD-PARTY-NOTICES.md).
