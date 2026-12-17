package io.github.ewwgkki.linger

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.core.content.FileProvider
import androidx.core.view.WindowCompat
import app.tauri.PermissionState
import app.tauri.annotation.Command
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File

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

  /** Rust answers a question from the car (`MediaHub.ask`): `{ req, items }` or `{ req, path }`. */
  @Command
  fun mediaAnswer(invoke: Invoke) {
    val a = invoke.getArgs()
    MediaHub.answer(a.optLong("req", 0L), a)
    invoke.resolve()
  }

  /** Status bar / gesture bar / cutout sizes in CSS pixels. */
  @Command
  fun insets(invoke: Invoke) {
    val r = JSObject()
    r.put("top", SafeArea.top.toDouble())
    r.put("bottom", SafeArea.bottom.toDouble())
    r.put("left", SafeArea.left.toDouble())
    r.put("right", SafeArea.right.toDouble())
    // Android's own dark mode (car head units switch it at dusk); the WebView doesn't always pass it on
    r.put("night", isNight(activity))
    invoke.resolve(r)
  }

  private val main = Handler(Looper.getMainLooper())
  private val sleep = Runnable { MediaHub.send("pause") }

  /** Sleep timer: pauses after `ms` milliseconds (0 cancels). Runs natively, so it fires in the background too. */
  @Command
  fun sleepTimer(invoke: Invoke) {
    val ms = invoke.getArgs().optLong("ms", 0L)
    main.removeCallbacks(sleep)
    if (ms > 0) main.postDelayed(sleep, ms)
    invoke.resolve()
  }

  /** Status bar and gesture bar icons: dark icons on a light page (`light` true), light icons on a dark one. */
  @Command
  fun systemBars(invoke: Invoke) {
    val light = invoke.getArgs().optBoolean("light", true)
    activity.runOnUiThread {
      val c = WindowCompat.getInsetsController(activity.window, activity.window.decorView)
      c.isAppearanceLightStatusBars = light
      c.isAppearanceLightNavigationBars = light
    }
    invoke.resolve()
  }

  /**
   * In-app update: opens Android's installer on an APK that Linger downloaded into its cache.
   * The user confirms there. Resolves `{ needsPermission: true }` after opening the settings page
   * where Linger may be allowed to install apps (Android 8+ asks once); with `ask: false` it
   * only reports that.
   */
  @Command
  fun installApk(invoke: Invoke) {
    // store builds are updated by the store and may not install apps
    if (BuildConfig.STORE.isNotEmpty()) {
      invoke.reject("store build")
      return
    }
    val file = File(invoke.getArgs().optString("path", ""))
    val cache = activity.cacheDir.canonicalFile
    if (!file.isFile || !file.canonicalPath.startsWith(cache.path + File.separator)) {
      invoke.reject("no update file")
      return
    }
    val r = JSObject()
    if (Build.VERSION.SDK_INT >= 26 && !activity.packageManager.canRequestPackageInstalls()) {
      if (invoke.getArgs().optBoolean("ask", true)) activity.startActivity(
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + activity.packageName))
      )
      r.put("needsPermission", true)
      invoke.resolve(r)
      return
    }
    val uri = FileProvider.getUriForFile(activity, activity.packageName + ".fileprovider", file)
    val intent = Intent(Intent.ACTION_VIEW)
      .setDataAndType(uri, "application/vnd.android.package-archive")
      .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    activity.startActivity(intent)
    r.put("needsPermission", false)
    invoke.resolve(r)
  }
}
