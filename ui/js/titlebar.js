// Windows: paints the native title bar and window border in the theme's background colour, so the
// window has no white strip on top (macOS draws the theme under a see-through bar instead).
import { api, isMock } from './api.js';

const isWindows = !isMock && /^Win/.test(navigator.platform || '');

/** 'rgb(1, 2, 3)' / 'rgba(1, 2, 3, 1)' → [1, 2, 3]; null for anything else. */
export function parseRgb(css) {
  const m = /^rgba?\(\s*(\d+)[\s,]+(\d+)[\s,]+(\d+)/.exec(css || '');
  return m ? [+m[1], +m[2], +m[3]] : null;
}

/** Dark enough that the caption buttons should be white. */
export const isDarkRgb = ([r, g, b]) => 0.2126 * r + 0.7152 * g + 0.0722 * b < 128;

/** The theme's background and text colours, as the browser resolves them. */
function themeColours() {
  const probe = document.createElement('div');
  probe.style.cssText = 'position:absolute;width:0;height:0;visibility:hidden;background:var(--bg);color:var(--ink)';
  document.body.appendChild(probe);
  const cs = getComputedStyle(probe);
  const out = { bg: parseRgb(cs.backgroundColor), ink: parseRgb(cs.color) };
  probe.remove();
  return out;
}

let last = '';
function paint() {
  const { bg, ink } = themeColours();
  if (!bg || !ink) return;
  const key = `${bg}|${ink}`;
  if (key === last) return;
  last = key;
  api.invoke('window_caption', { bg, ink, dark: isDarkRgb(bg) }).catch((e) => console.error('window_caption', e));
}

export function initTitlebar() {
  if (!isWindows) return;
  paint();
  // theme picked in Settings, or the system switching between light and dark
  new MutationObserver(paint).observe(document.documentElement, { attributes: true, attributeFilter: ['data-skin', 'data-theme'] });
  if (typeof matchMedia === 'function') matchMedia('(prefers-color-scheme: dark)').addEventListener('change', paint);
}
