// Interface updates (src-tauri/src/uiota.rs): the app downloads a new interface in the background and
// shows it the next time it opens. This is the page's side of that, for the desktop and the phone.
import { api } from './api.js';

export const initialUi = () => ({ rev: 0, pending: false });

/**
 * The page is up and usable. Every interface must call this at the end of its start-up: one that
 * does not is taken for broken, and the app goes back to the previous interface.
 */
export function reportReady() {
  document.documentElement.dataset.ready = '1'; // read by scripts/smoke-ui.sh
  api.invoke('ui_ready').catch((e) => console.error('ui_ready', e));
}

/** Which interface update is on screen and whether one is waiting; `check` looks for a newer one first. */
export async function uiState(check = false) {
  try {
    return (await api.invoke('ui_state', { check })) || initialUi();
  } catch (e) {
    console.error('ui_state', e);
    return initialUi();
  }
}

/** Calls back when a new interface has been downloaded. */
export const onUiReady = (cb) => api.listen('ui-update://ready', cb);

/** Reloads the page with the waiting interface; the music keeps playing. */
export const applyUi = () => api.invoke('ui_apply').catch((e) => { console.error('ui_apply', e); return false; });

/** The full version text: `t` is passed in so this stays free of the page's language setup. */
export const versionText = (t, version, ui) => (ui.rev ? t('update.versionUi', { version, rev: ui.rev }) : t('update.version', { version }));
