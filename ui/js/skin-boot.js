// Runs before the first paint so a saved theme does not flash the default one.
(function () {
  try {
    var s = localStorage.getItem('linger.skin');
    if (s === 'paper' || s === 'fresh' || s === 'record') document.documentElement.dataset.skin = s;
  } catch (_) { /* storage unavailable */ }
})();
