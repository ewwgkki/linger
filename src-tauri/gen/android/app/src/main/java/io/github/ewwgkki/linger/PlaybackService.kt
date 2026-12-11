package io.github.ewwgkki.linger

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.ServiceCompat

/**
 * Keeps Linger running while music plays with the screen off or another app in front,
 * and shows the media notification (which is also the lock-screen player).
 */
class PlaybackService : Service() {
  companion object {
    private const val CHANNEL = "playback"
    private const val ID = 1
    private const val ACTION_REFRESH = "refresh"

    /** Redraws the notification after a song or play/pause change. */
    fun refresh(context: Context) {
      runCatching {
        context.startService(Intent(context, PlaybackService::class.java).setAction(ACTION_REFRESH))
      }
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onCreate() {
    super.onCreate()
    if (Build.VERSION.SDK_INT >= 26) {
      val nm = getSystemService(NotificationManager::class.java)
      if (nm.getNotificationChannel(CHANNEL) == null) {
        val ch = NotificationChannel(CHANNEL, getString(R.string.playback_channel), NotificationManager.IMPORTANCE_LOW)
        ch.setShowBadge(false)
        nm.createNotificationChannel(ch)
      }
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    when (intent?.action) {
      "previous" -> MediaHub.send("previous")
      "toggle" -> MediaHub.send("toggle")
      "next" -> MediaHub.send("next")
    }
    val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK else 0
    runCatching { ServiceCompat.startForeground(this, ID, build(), type) }
      .onFailure { android.util.Log.w("Linger", "cannot show the playback notification", it) }
    return START_NOT_STICKY
  }

  private fun action(name: String, icon: Int, label: String, code: Int): Notification.Action {
    val pi = PendingIntent.getService(
      this, code, Intent(this, PlaybackService::class.java).setAction(name),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    )
    @Suppress("DEPRECATION")
    return Notification.Action.Builder(icon, label, pi).build()
  }

  private fun build(): Notification {
    val np = MediaHub.current
    val playing = np?.playing == true
    val b = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else {
      @Suppress("DEPRECATION")
      Notification.Builder(this)
    }
    val open = packageManager.getLaunchIntentForPackage(packageName)?.let {
      PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }
    b.setSmallIcon(R.drawable.ic_notification)
      .setColor(getColor(R.color.linger_orange))
      .setCategory(Notification.CATEGORY_TRANSPORT)
      .setContentTitle(np?.title ?: "Linger")
      .setContentText(np?.artist ?: "")
      .setLargeIcon(MediaHub.art)
      .setContentIntent(open)
      .setOngoing(playing)
      .setShowWhen(false)
      .setVisibility(Notification.VISIBILITY_PUBLIC)
      .addAction(action("previous", android.R.drawable.ic_media_previous, "Previous", 1))
      .addAction(
        if (playing) action("toggle", android.R.drawable.ic_media_pause, "Pause", 2)
        else action("toggle", android.R.drawable.ic_media_play, "Play", 2)
      )
      .addAction(action("next", android.R.drawable.ic_media_next, "Next", 3))
      .setStyle(Notification.MediaStyle().setMediaSession(MediaHub.token()).setShowActionsInCompactView(0, 1, 2))
    return b.build()
  }
}
