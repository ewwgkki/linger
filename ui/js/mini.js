// Mini player: the window becomes a small always-on-top bar with the song and the play controls.
import { t } from './i18n.js';
import { api } from './api.js';
import { setPlayerHeight } from './player.js';
import { nowPlayingOpen, closeNowPlaying } from './nowplaying.js';

const $ = (id) => document.getElementById(id);
let on = false;
let busy = false;
/** Where the page was scrolled when the mini player opened (the hidden page loses its scroll). */
let savedScroll = 0;

/** The button's words for the current mode. */
export const miniKey = (mini) => (mini ? 'mini.close' : 'mini.open');

function paint() {
  // nothing on the hidden page keeps the keyboard (typing would land in the hidden search box)
  if (on && $('app').contains(document.activeElement)) document.activeElement.blur();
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
    if (next) {
      // the mini player replaces the play page: back in the full window is the normal page
      if (nowPlayingOpen()) closeNowPlaying();
      savedScroll = scrollY;
    }
    await api.invoke('window_mini', { on: next });
    on = next;
    paint();
    // Space should play or pause, not press this button again
    $('minibtn').blur();
    if (!on) restoreScroll();
  } catch (e) {
    console.error('window_mini', e);
  } finally {
    busy = false;
  }
}

/** Back to where the list was, once the full layout has its height again (the window may still be growing). */
function restoreScroll() {
  const y = savedScroll;
  const go = () => { if (!on) scrollTo(0, y); };
  requestAnimationFrame(go);
  setTimeout(go, 250);
}

export const isMini = () => on;

export function initMini(onLanguage) {
  $('minibtn').onclick = () => setMini(!on);
  onLanguage(paint);
}
