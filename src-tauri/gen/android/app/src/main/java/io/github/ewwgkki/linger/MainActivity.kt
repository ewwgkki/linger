package io.github.ewwgkki.linger

import android.os.Bundle
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/** System bar sizes in CSS pixels, read by the UI through `android_insets`. */
object SafeArea {
  @Volatile var top = 0f
  @Volatile var bottom = 0f
  @Volatile var left = 0f
  @Volatile var right = 0f
}

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }

  override fun onWebViewCreate(webView: WebView) {
    // Linger draws under the status bar and gesture bar; tell the UI how much room they take
    ViewCompat.setOnApplyWindowInsetsListener(webView) { v, insets ->
      val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
      val d = resources.displayMetrics.density
      SafeArea.top = bars.top / d
      SafeArea.bottom = bars.bottom / d
      SafeArea.left = bars.left / d
      SafeArea.right = bars.right / d
      ViewCompat.onApplyWindowInsets(v, insets)
    }
    // Back: close a panel, else go back inside Linger; on the first page, leave Linger playing in the background
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        // the UI first closes an open panel (menu, dialog, full-screen player, queue, sidebar)
        webView.evaluateJavascript("(window.__lingerBack && window.__lingerBack()) ? 1 : 0") { closed ->
          if (closed == "1") return@evaluateJavascript
          if (webView.canGoBack()) webView.goBack() else moveTaskToBack(true)
        }
      }
    })
  }
}
