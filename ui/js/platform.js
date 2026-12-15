// Which device Linger runs on, for the few things that differ on a phone.
import { api, isMock } from './api.js';

export const isAndroid = !isMock && /Android/i.test(navigator.userAgent);

if (isAndroid) document.documentElement.classList.add('android');

const sysDark = typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : null;
let night = null; // Android's own dark-mode switch; null until it has answered (then the WebView's guess is used)
/** Dark colours on? Follows Android's dark mode, which a car head unit turns on at night. */
export const isDark = () => night ?? !!(sysDark && sysDark.matches);

const DARK_Q = /\(\s*prefers-color-scheme\s*:\s*dark\s*\)/gi;
const orig = new WeakMap();
/** Rewrites every `@media (prefers-color-scheme:dark)` block to always or never apply. Some WebViews
 *  (car head units especially) don't report Android's dark mode to CSS, or not when it changes. */
function forceScheme(dark) {
  const walk = (rules) => {
    for (const r of rules) {
      if (r.media && r.cssRules) {
        if (!orig.has(r)) orig.set(r, r.media.mediaText);
        const o = orig.get(r);
        if (DARK_Q.test(o)) { DARK_Q.lastIndex = 0; r.media.mediaText = o.replace(DARK_Q, dark ? '(min-width:0px)' : '(max-width:-1px)'); }
        DARK_Q.lastIndex = 0;
        walk(r.cssRules);
      }
    }
  };
  for (const sh of document.styleSheets) { try { walk(sh.cssRules); } catch (_) { /* not ours */ } }
  document.documentElement.style.colorScheme = dark ? 'dark' : 'light';
}
function setNight(on) {
  on = !!on;
  if (on === night) return;
  night = on;
  forceScheme(on);
  window.dispatchEvent(new Event('linger-scheme'));
}
globalThis.__lingerNight = setNight;

/** Android draws Linger under the status bar and gesture bar: leave room for them (CSS `--safe-*`). */
async function applyInsets() {
  const i = await api.invoke('android_insets').catch(() => null);
  if (!i) return;
  const root = document.documentElement.style;
  for (const side of ['top', 'bottom', 'left', 'right']) root.setProperty(`--safe-${side}`, `${Math.max(0, +i[side] || 0)}px`);
  if (typeof i.night === 'boolean') setNight(i.night);
}

export function initPlatform() {
  if (!isAndroid) return;
  applyInsets();
  // rotating the phone moves the bars
  window.addEventListener('resize', () => applyInsets());
  // back from the background: dark mode may have switched meanwhile
  document.addEventListener('visibilitychange', () => { if (!document.hidden) applyInsets(); });
  if (sysDark) sysDark.addEventListener('change', () => applyInsets());
}
