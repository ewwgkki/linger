package io.github.ewwgkki.linger

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.SystemClock
import androidx.core.content.ContextCompat
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject

/** What Rust sends with `updateMedia` (see `src/android/media.rs`). */
data class NowPlaying(
  val active: Boolean,
  val id: String,
  val title: String,
  val artist: String,
  val album: String,
  val durationMs: Long,
  val positionMs: Long,
  val playing: Boolean,
  val cover: String?,
)

/**
 * The system side of playback: the media session (notification, lock screen, headset and
 * Bluetooth buttons), audio focus, and the "headphones unplugged" signal. Rust plays the audio;
 * button presses go back to Rust through `waitMediaCommand`.
 */
object MediaHub {
  private const val MAX_QUEUED = 8

  private lateinit var app: Context
  private var session: MediaSession? = null
  var current: NowPlaying? = null
    private set
  var art: Bitmap? = null
    private set
  private var artPath: String? = null

  private var waiting: Invoke? = null
  private val queued = ArrayDeque<JSObject>()

  private var audio: AudioManager? = null
  private var focusRequest: AudioFocusRequest? = null
  private var hasFocus = false
  private var pausedByFocus = false
  private var noisyRegistered = false
  private var serviceStarted = false

  private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
    when (change) {
      AudioManager.AUDIOFOCUS_LOSS -> {
        // another app took over for good (a music app, a video)
        hasFocus = false
        pausedByFocus = false
        send("pause")
      }
      AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
        // a call, a voice assistant: pause, resume afterwards
        if (current?.playing == true) {
          pausedByFocus = true
          send("pause")
        }
      }
      AudioManager.AUDIOFOCUS_GAIN -> {
        hasFocus = true
        if (pausedByFocus) {
          pausedByFocus = false
          send("play")
        }
      }
      // AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK: the system lowers the volume for us
    }
  }

  private val noisy = object : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
      if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) send("pause")
    }
  }

  @Synchronized
  fun init(context: Context) {
    if (session != null) return
    app = context.applicationContext
    audio = app.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    session = MediaSession(app, "Linger").apply {
      setCallback(object : MediaSession.Callback() {
        override fun onPlay() = send("play")
        override fun onPause() = send("pause")
        override fun onStop() = send("pause")
        override fun onSkipToNext() = send("next")
        override fun onSkipToPrevious() = send("previous")
        override fun onSeekTo(pos: Long) = send("seekTo", pos / 1000.0)
      })
      val open = app.packageManager.getLaunchIntentForPackage(app.packageName)
      if (open != null) {
        setSessionActivity(
          android.app.PendingIntent.getActivity(
            app, 0, open,
            android.app.PendingIntent.FLAG_IMMUTABLE or android.app.PendingIntent.FLAG_UPDATE_CURRENT
          )
        )
      }
    }
  }

  fun token(): MediaSession.Token? = session?.sessionToken

  /** A button was pressed: hand it to Rust (or keep it until Rust asks). */
  @Synchronized
  fun send(cmd: String, value: Double = 0.0) {
    val msg = JSObject()
    msg.put("cmd", cmd)
    msg.put("value", value)
    val w = waiting
    if (w != null) {
      waiting = null
      w.resolve(msg)
    } else {
      if (queued.size >= MAX_QUEUED) queued.removeFirst()
      queued.addLast(msg)
    }
  }

  /** Rust waits here for the next button press. */
  @Synchronized
  fun waitCommand(invoke: Invoke) {
    val next = queued.removeFirstOrNull()
    if (next != null) {
      invoke.resolve(next)
    } else {
      waiting = invoke
    }
  }

  @Synchronized
  fun update(np: NowPlaying) {
    val s = session ?: return
    current = np
    if (!np.active) {
      s.isActive = false
      abandonFocus()
      setNoisy(false)
      stopService()
      return
    }
    if (np.cover != artPath) {
      artPath = np.cover
      art = np.cover?.let { runCatching { BitmapFactory.decodeFile(it) }.getOrNull() }
    }
    val meta = MediaMetadata.Builder()
      .putString(MediaMetadata.METADATA_KEY_MEDIA_ID, np.id)
      .putString(MediaMetadata.METADATA_KEY_TITLE, np.title)
      .putString(MediaMetadata.METADATA_KEY_ARTIST, np.artist)
      .putString(MediaMetadata.METADATA_KEY_ALBUM, np.album)
      .putLong(MediaMetadata.METADATA_KEY_DURATION, np.durationMs)
    art?.let { meta.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) }
    s.setMetadata(meta.build())
    val actions = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
      PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_SKIP_TO_NEXT or
      PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_SEEK_TO or PlaybackState.ACTION_STOP
    s.setPlaybackState(
      PlaybackState.Builder()
        .setActions(actions)
        .setState(
          if (np.playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
          np.positionMs,
          if (np.playing) 1f else 0f,
          SystemClock.elapsedRealtime()
        )
        .build()
    )
    s.isActive = true
    if (np.playing) {
      pausedByFocus = false
      if (!requestFocus()) {
        send("pause") // a call is going on
        return
      }
      setNoisy(true)
      startService()
    } else {
      setNoisy(false)
    }
    if (serviceStarted) PlaybackService.refresh(app)
  }

  private fun requestFocus(): Boolean {
    if (hasFocus) return true
    val am = audio ?: return true
    val granted = if (Build.VERSION.SDK_INT >= 26) {
      val req = focusRequest ?: AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(
          AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .build()
        )
        .setOnAudioFocusChangeListener(focusListener)
        .build()
        .also { focusRequest = it }
      am.requestAudioFocus(req)
    } else {
      @Suppress("DEPRECATION")
      am.requestAudioFocus(focusListener, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN)
    }
    hasFocus = granted == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
    return hasFocus
  }

  private fun abandonFocus() {
    val am = audio ?: return
    if (Build.VERSION.SDK_INT >= 26) {
      focusRequest?.let { am.abandonAudioFocusRequest(it) }
    } else {
      @Suppress("DEPRECATION")
      am.abandonAudioFocus(focusListener)
    }
    hasFocus = false
    pausedByFocus = false
  }

  private fun setNoisy(on: Boolean) {
    if (on == noisyRegistered) return
    if (on) {
      ContextCompat.registerReceiver(
        app, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY), ContextCompat.RECEIVER_NOT_EXPORTED
      )
    } else {
      runCatching { app.unregisterReceiver(noisy) }
    }
    noisyRegistered = on
  }

  private fun startService() {
    if (serviceStarted) return
    // started while the user plays: the app is in front, or a media button allows it
    runCatching {
      ContextCompat.startForegroundService(app, Intent(app, PlaybackService::class.java))
      serviceStarted = true
    }.onFailure { android.util.Log.w("Linger", "cannot start playback service", it) }
  }

  private fun stopService() {
    if (!serviceStarted) return
    app.stopService(Intent(app, PlaybackService::class.java))
    serviceStarted = false
  }
}
