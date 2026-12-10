// Phone theme before the first paint (paper, record or fresh), so the page never flashes another one.
// Browser previews may pass ?mtheme=<name>.
(() => {
  const THEMES = ['paper', 'record', 'fresh'];
  let v = new URLSearchParams(location.search).get('mtheme');
  if (!THEMES.includes(v)) try { v = JSON.parse(localStorage.getItem('linger.m.theme')); } catch (_) { v = null; }
  document.documentElement.dataset.mtheme = THEMES.includes(v) ? v : 'paper';
})();
