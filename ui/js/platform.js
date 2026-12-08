// Which device Linger runs on, for the few things that differ on a phone.
import { api, isMock } from './api.js';

export const isAndroid = !isMock && /Android/i.test(navigator.userAgent);

if (isAndroid) document.documentElement.classList.add('android');

/** Android draws Linger under the status bar and gesture bar: leave room for them (CSS `--safe-*`). */
async function applyInsets() {
  const i = await api.invoke('android_insets').catch(() => null);
  if (!i) return;
  const root = document.documentElement.style;
  for (const side of ['top', 'bottom', 'left', 'right']) root.setProperty(`--safe-${side}`, `${Math.max(0, +i[side] || 0)}px`);
}

export function initPlatform() {
  if (!isAndroid) return;
  applyInsets();
  // rotating the phone moves the bars
  window.addEventListener('resize', () => applyInsets());
}
