package io.github.ewwgkki.linger

import android.content.Context
import android.media.MediaDescription
import android.media.browse.MediaBrowser.MediaItem
import android.os.Bundle
import android.os.Process
import android.service.media.MediaBrowserService
import org.json.JSONObject

/** Apps that may browse Linger's library: Android Auto, Google's car assistant, the Android Automotive media centre. */
private val CAR_APPS = setOf(
  "com.google.android.projection.gearhead",
  "com.google.android.carassistant",
  "com.google.android.googlequicksearchbox",
  "com.android.car.media",
)
/** Bluetooth: head units that browse over Bluetooth go through it. */
private const val BLUETOOTH_UID = 1002

/** Whether [pkg] (running as [uid]) may list songs and read covers: a car, the system, or Linger itself. */
fun carAllowed(pkg: String?, uid: Int): Boolean =
  uid == Process.myUid() || uid == Process.SYSTEM_UID || uid == BLUETOOTH_UID || pkg in CAR_APPS

/**
 * Android Auto: the car draws its own screens and asks this service what to list (songs, albums,
 * artists, playlists). The lists come from Linger's library in Rust (`src/carbrowse.rs`); a song
 * picked in the car plays through the same media session as the notification (`MediaHub`).
 */
class AutoService : MediaBrowserService() {
  companion object {
    private const val ROOT = "root"

    // content styles Android Auto understands
    private const val STYLE_SUPPORTED = "android.media.browse.CONTENT_STYLE_SUPPORTED"
    private const val STYLE_BROWSABLE = "android.media.browse.CONTENT_STYLE_BROWSABLE_HINT"
    private const val STYLE_PLAYABLE = "android.media.browse.CONTENT_STYLE_PLAYABLE_HINT"
    private const val STYLE_LIST = 1
    private const val STYLE_GRID = 2
  }

  override fun onCreate() {
    super.onCreate()
    MediaHub.init(this)
    MediaHub.token()?.let { sessionToken = it }
  }

  override fun onGetRoot(clientPackageName: String, clientUid: Int, rootHints: Bundle?): BrowserRoot? {
    if (!carAllowed(clientPackageName, clientUid)) return null
    // "resume what was playing" cards (system media controls): not offered
    if (rootHints?.getBoolean(BrowserRoot.EXTRA_RECENT) == true) return null
    val extras = Bundle()
    extras.putBoolean(STYLE_SUPPORTED, true)
    extras.putInt(STYLE_BROWSABLE, STYLE_LIST)
    extras.putInt(STYLE_PLAYABLE, STYLE_LIST)
    return BrowserRoot(ROOT, extras)
  }

  override fun onLoadChildren(parentId: String, result: Result<MutableList<MediaItem>>) {
    if (parentId == ROOT) {
      result.sendResult(tabs())
      return
    }
    result.detach()
    MediaHub.ask("browse", parentId, MediaHub.WAKE_WAIT_MS) { data ->
      val items = mutableListOf<MediaItem>()
      if (data == null) {
        MediaHub.showError(getString(R.string.auto_open_phone))
      } else {
        if (parentId == "lists") {
          items += folder("liked", getString(R.string.auto_liked))
          items += folder("added", getString(R.string.auto_added))
          items += folder("played", getString(R.string.auto_played))
        }
        val rows = data.optJSONArray("items")
        if (rows != null) for (i in 0 until rows.length()) {
          rows.optJSONObject(i)?.let { items += row(it) }
        }
      }
      // the car may have gone away meanwhile
      runCatching { result.sendResult(items) }
    }
  }

  /** The car's tabs. */
  private fun tabs(): MutableList<MediaItem> = mutableListOf(
    folder("songs", getString(R.string.auto_songs)),
    folder("albums", getString(R.string.auto_albums), grid = true),
    folder("artists", getString(R.string.auto_artists)),
    folder("lists", getString(R.string.auto_playlists)),
  )

  private fun folder(id: String, title: String, grid: Boolean = false): MediaItem {
    val d = MediaDescription.Builder().setMediaId(id).setTitle(title)
    if (grid) {
      val extras = Bundle()
      extras.putInt(STYLE_BROWSABLE, STYLE_GRID)
      d.setExtras(extras)
    }
    return MediaItem(d.build(), MediaItem.FLAG_BROWSABLE)
  }

  private fun row(o: JSONObject): MediaItem {
    val count = if (o.isNull("count")) null else o.optInt("count")
    val subtitle = listOfNotNull(
      o.optString("subtitle", "").ifEmpty { null },
      count?.let { resources.getQuantityString(R.plurals.auto_song_count, it, it) },
    ).joinToString(" · ")
    val d = MediaDescription.Builder()
      .setMediaId(o.optString("id"))
      .setTitle(o.optString("title"))
      .setSubtitle(subtitle)
    if (!o.isNull("cover")) d.setIconUri(CoverProvider.uri(this, o.optString("cover")))
    val flag = if (o.optBoolean("playable")) MediaItem.FLAG_PLAYABLE else MediaItem.FLAG_BROWSABLE
    return MediaItem(d.build(), flag)
  }
}

/** For [CoverProvider] and others that only have a context. */
internal fun Context.carCoverAuthority() = "$packageName.carcovers"
