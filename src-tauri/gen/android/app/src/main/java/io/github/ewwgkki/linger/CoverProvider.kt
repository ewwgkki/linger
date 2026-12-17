package io.github.ewwgkki.linger

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.net.Uri
import android.os.Binder
import android.os.ParcelFileDescriptor
import android.util.LruCache
import java.io.File
import java.io.FileNotFoundException
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Song covers for the car's lists (`content://<app>.carcovers/<song id>`). Only cars and the
 * system may read them. The car asks only for the rows on screen; Rust finds each cover.
 */
class CoverProvider : ContentProvider() {
  companion object {
    private val ID = Regex("[0-9a-f]{1,64}")
    private val paths = LruCache<String, String>(1000)

    fun uri(c: Context, songId: String): Uri =
      Uri.Builder().scheme("content").authority(c.carCoverAuthority()).appendPath(songId).build()
  }

  override fun onCreate() = true

  override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
    if (!carAllowed(callingPackage, Binder.getCallingUid())) throw SecurityException("covers are for cars")
    val id = uri.lastPathSegment?.takeIf { ID.matches(it) } ?: throw FileNotFoundException()
    val path = paths.get(id) ?: lookup(id)?.also { paths.put(id, it) } ?: throw FileNotFoundException(id)
    val f = File(path)
    if (!f.isFile) {
      paths.remove(id)
      throw FileNotFoundException(id)
    }
    return ParcelFileDescriptor.open(f, ParcelFileDescriptor.MODE_READ_ONLY)
  }

  /** Asks Rust where the cover is; nothing when Linger isn't running (no waiting for it here). */
  private fun lookup(id: String): String? {
    if (!MediaHub.ready) return null
    val done = CountDownLatch(1)
    var found: String? = null
    MediaHub.ask("cover", id, 4000) { data ->
      if (data != null && !data.isNull("path")) found = data.optString("path").ifEmpty { null }
      done.countDown()
    }
    done.await(5, TimeUnit.SECONDS)
    return found
  }

  override fun getType(uri: Uri) = "image/*"
  override fun query(uri: Uri, p: Array<out String>?, s: String?, a: Array<out String>?, o: String?): Cursor? = null
  override fun insert(uri: Uri, values: ContentValues?): Uri? = null
  override fun delete(uri: Uri, s: String?, a: Array<out String>?) = 0
  override fun update(uri: Uri, v: ContentValues?, s: String?, a: Array<out String>?) = 0
}
