package io.github.ewwgkki.linger

import android.Manifest
import android.app.Activity
import android.os.Build
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/** Android-only helpers for Linger, called from Rust (`src/android.rs`). */
@TauriPlugin(
  permissions = [
    // Android 13+: songs only
    Permission(strings = [Manifest.permission.READ_MEDIA_AUDIO], alias = "audio"),
    // Android 12 and older: shared storage
    Permission(strings = [Manifest.permission.READ_EXTERNAL_STORAGE], alias = "storage"),
  ]
)
class LingerPlugin(private val activity: Activity) : Plugin(activity) {
  init {
    MediaHub.init(activity)
  }

  private fun musicAlias() = if (Build.VERSION.SDK_INT >= 33) "audio" else "storage"

  private fun musicResult(): JSObject {
    val r = JSObject()
    r.put("granted", getPermissionState(musicAlias()) == PermissionState.GRANTED)
    return r
  }

  /** Asks for the music permission if needed; resolves `{ granted }`. */
  @Command
  fun requestMusicAccess(invoke: Invoke) {
    if (getPermissionState(musicAlias()) == PermissionState.GRANTED) {
      invoke.resolve(musicResult())
    } else {
      requestPermissionForAlias(musicAlias(), invoke, "musicAccessCallback")
    }
  }

  @PermissionCallback
  private fun musicAccessCallback(invoke: Invoke) {
    invoke.resolve(musicResult())
  }

  /** The current song and play state, for the notification and lock screen. */
  @Command
  fun updateMedia(invoke: Invoke) {
    val a = invoke.getArgs()
    MediaHub.update(
      NowPlaying(
        active = a.optBoolean("active", false),
        id = a.optString("id", ""),
        title = a.optString("title", ""),
        artist = a.optString("artist", ""),
        album = a.optString("album", ""),
        durationMs = a.optLong("durationMs", 0),
        positionMs = a.optLong("positionMs", 0),
        playing = a.optBoolean("playing", false),
        cover = if (a.isNull("cover")) null else a.optString("cover"),
      )
    )
    invoke.resolve()
  }

  /** Resolves with the next button press `{ cmd, value }`; Rust calls it in a loop. */
  @Command
  fun waitMediaCommand(invoke: Invoke) {
    MediaHub.waitCommand(invoke)
  }

  /** Status bar / gesture bar / cutout sizes in CSS pixels. */
  @Command
  fun insets(invoke: Invoke) {
    val r = JSObject()
    r.put("top", SafeArea.top.toDouble())
    r.put("bottom", SafeArea.bottom.toDouble())
    r.put("left", SafeArea.left.toDouble())
    r.put("right", SafeArea.right.toDouble())
    invoke.resolve(r)
  }
}
