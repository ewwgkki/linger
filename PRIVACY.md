# Linger Privacy Policy

**Effective date: December 14, 2026**

Linger (余音) is a free, open-source music player for Android, Windows and macOS. It has no ads, no accounts and no analytics. This policy explains what the app does with your data. It applies to every version of Linger, including the Android app on Google Play.

## The short version

- Linger does not collect, sell or share any personal data.
- There is no sign-in, no tracking, no ads, no analytics and no crash reporting.
- Your library, playlists, favorites and play history stay on your device.
- The only things that go online are optional look-ups of lyrics and album covers (which send a song's title and artist) and the check for app updates.

## Data stored on your device

Linger keeps the following only on your device, in the app's own storage:

- Your music library index (file paths, tags such as title, artist and album, duration, loudness).
- Playlists, favorites, play counts and listening history (used for things like "Most played" and the listening recap).
- Settings, and lyrics and covers that were downloaded and cached.
- Optional backups of playlists and favorites, saved in the app's own data folder.

None of this is uploaded anywhere. Linger never changes or deletes your music files. Uninstalling the app removes this data (Android), or you can delete the app's data folder (desktop).

## When Linger connects to the internet

Linger only contacts the services below. It sends no account, device identifier, advertising ID or location to any of them.

| What | Service | What is sent | Can I turn it off? |
| --- | --- | --- | --- |
| Lyrics look-up | [LRCLIB](https://lrclib.net) | Song title, artist, and when known album and duration | Used when a song has no local lyrics |
| Lyrics look-up | NetEase Cloud Music (music.163.com) | Song title and artist | Yes: Settings, "NetEase lyrics" |
| Missing album covers | NetEase Cloud Music and Apple iTunes Search (itunes.apple.com) | Song or album title and artist | Yes: Settings, "Find missing covers online" |
| Manual lyrics or cover search | Same services as above | The words you type into the search box | Only runs when you press Search |
| Update check | GitHub (github.com, api.github.com) | A request for the latest Linger release and interface update | Desktop and the GitHub version of the Android app; on desktop, automatic checks can be turned off in Settings |

As with any web request, these services can see your IP address. Their own privacy policies apply to what they do with it. Linger does not send them anything that identifies you.

The Google Play version of Linger is updated through Google Play.

## Android permissions

- **Music and audio (READ_MEDIA_AUDIO, or storage on Android 12 and older):** to find and play the songs on your phone.
- **Foreground service for media playback:** to keep music playing with the screen off, with playback controls in the notification and on the lock screen.
- **Internet:** for the optional lyrics and cover look-ups described above.
- **Install apps (REQUEST_INSTALL_PACKAGES), GitHub version only:** to hand a downloaded Linger update to Android's installer, which always asks you to confirm.

## Children

Linger is a general-audience music player. It does not knowingly collect any data from anyone, including children under 13.

## Changes to this policy

If this policy changes, the new version will be posted here with a new effective date. The full history of changes is visible in this file's history on GitHub.

## Contact

Questions about privacy can be sent by opening an issue at <https://github.com/ewwgkki/linger/issues>.
