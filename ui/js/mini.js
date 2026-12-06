// Mini player: the window becomes a small always-on-top bar with the song and the play controls.
import { t } from './i18n.js';
import { api } from './api.js';
import { setPlayerHeight } from './player.js';

const $ = (id) => document.getElementById(id);
let on = false;
let busy = false;

/** The button's words for the current mode. */
export const miniKey = (mini) => (mini ? 'mini.close' : 'mini.open');

function paint() {
  document.body.classList.toggle('mini', on);
  // the full layout is back: measure the bar now, the window may still be growing
  if (!on) setPlayerHeight();
  const b = $('minibtn');
  b.setAttribute('aria-pressed', String(on));
  b.title = t(miniKey(on));
  b.setAttribute('aria-label', t(miniKey(on)));
}

export async function setMini(next) {
  if (busy || next === on) return;
  busy = true;
  try {
    await api.invoke('window_mini', { on: next });
    on = next;
    paint();
  } catch (e) {
    console.error('window_mini', e);
  } finally {
    busy = false;
  }
}

export const isMini = () => on;

export function initMini(onLanguage) {
  $('minibtn').onclick = () => setMini(!on);
  onLanguage(paint);
}
