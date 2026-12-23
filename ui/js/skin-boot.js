// Runs before the first paint so a saved theme does not flash the default one.
(function () {
  try {
    var s = localStorage.getItem('linger.skin');
    if (s === 'paper' || s === 'fresh' || s === 'record' || s === 'shan') document.documentElement.dataset.skin = s;
  } catch (_) { /* storage unavailable */ }
})();
// macOS: the title bar is see-through and the theme runs to the top edge; leave room for the
// red/yellow/green buttons and a strip to drag the window by (?mac=1 previews it in a browser).
(function () {
  var mac = /^Mac/.test(navigator.platform || '') && !!window.__TAURI_INTERNALS__;
  if (mac || /[?&]mac=1\b/.test(location.search)) document.documentElement.classList.add('mac-tb');
})();
