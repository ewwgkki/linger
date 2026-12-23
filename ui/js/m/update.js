// Phone updates (Settings > Other > Check for updates). Linger downloads the APK of the newest
// Android release; Android's own installer then asks the user to confirm. Uses the desktop
// update flow's pure state machine (../update.js) with a row instead of a card.
import { t } from '../i18n.js';
import { api } from '../api.js';
import { esc } from '../util.js';
import { nextUpdate, initialUpdate } from '../update.js';
import { initialUi, uiState, onUiReady, applyUi, versionText } from '../uiupdate.js';
import { icon, toast, openSheet, closeSheet, confirmSheet } from './ui.js';

const AUTO_CHECK_DELAY = 6000;
const ALLOW_INSTALL = 'm.update.allowInstall';
const TOLD_KEY = 'linger.m.updTold';

let state = initialUpdate();
let current = '';
let ui = initialUi();
// the Google Play build: the store updates the app, so there is no update row
let store = false;
let size = 0;

const send = (ev) => { state = nextUpdate(state, ev); paint(); };
const errKey = (e) => {
  const k = String((e && e.message) || e);
  return k.startsWith('update.') || k.startsWith('m.update.') ? k : 'update.checkFailed';
};
const mb = () => (size ? Math.max(1, Math.round(size / 1048576)) : 0);

/** A new interface is waiting, and no full update (which brings its own) is on offer. */
const uiWaiting = () => ui.pending && ['idle', 'latest'].includes(state.phase);

/** Inside of the settings row, for the current state. */
function rowInner(s) {
  const v = { version: s.version };
  const chev = `<span class="v">${icon('chev')}</span>`;
  const line = (title, sub, cls = '', right = chev) => `<span class="t">${esc(title)}<small class="${cls}">${esc(sub)}</small></span>${right}`;
  if (uiWaiting()) return line(t('update.uiReady'), t('m.update.uiReadyHint'), 'upd-good');
  switch (s.phase) {
    case 'checking': return line(t('update.check'), t('update.checking'), '', '');
    case 'latest': return line(t('update.check'), t('update.latest'), 'upd-good');
    case 'error': return line(t('update.check'), t(s.error), 'upd-bad', `<span class="v">${esc(t('update.retry'))}</span>`);
    case 'available': return line(t('update.available', v), mb() ? t('m.update.availableHint', { mb: mb() }) : t('update.showNotes'), 'upd-good');
    case 'downloading':
      return `<span class="t">${esc(t('update.downloading', v))}<small>${s.pct}%</small><span class="upd-bar"><i style="width:${s.pct}%"></i></span></span><span class="v">${esc(t('dlg.cancel'))}</span>`;
    case 'ready':
    case 'installing':
      return s.error
        ? line(t('update.ready', v), t(s.error), s.error === ALLOW_INSTALL ? '' : 'upd-bad')
        : line(t('update.ready', v), t('m.update.readyHint'), 'upd-good');
    default: return line(t('update.check'), current ? versionText(t, current, ui) : '');
  }
}

/** The settings row; `bindUpdateRow` wires it up once the page is in the document. */
export function updateRow() {
  if (store) return '';
  return `<button type="button" class="srow" id="updrow">${rowInner(state)}</button>`;
}

export function bindUpdateRow(el) {
  const b = el.querySelector('#updrow');
  if (b) b.onclick = () => tap();
}

function paint() {
  const b = document.getElementById('updrow');
  if (b) b.innerHTML = rowInner(state);
}

function setUi(next) {
  ui = next;
  paint();
}

async function check(manual) {
  if (['downloading', 'installing'].includes(state.phase)) return;
  if (manual) send({ type: 'check' });
  try {
    const [info] = await Promise.all([api.invoke('update_check', { manual }), manual && uiState(true).then(setUi)]);
    size = (info && info.size) || 0;
    if (info || manual) send({ type: 'found', info, manual });
    if (info && !manual) tellOnce(info.version);
  } catch (e) {
    console.error('update_check', e);
    send({ type: 'checkFailed', manual, error: errKey(e) });
  }
}

/** A quiet check found a new version: say so once per version. */
function tellOnce(version) {
  let told = '';
  try { told = localStorage.getItem(TOLD_KEY) || ''; } catch (_) { /* ignore */ }
  if (told === version) return;
  try { localStorage.setItem(TOLD_KEY, version); } catch (_) { /* ignore */ }
  toast(t('m.update.found', { version }), 6000);
}

function notesSheet() {
  const notes = state.notes ? `<p class="sh-text upd-notes">${esc(state.notes)}</p>` : '';
  openSheet(`<div class="sh-title">${esc(t('update.available', { version: state.version }))}</div>${notes}
    <div class="sh-acts"><button type="button" class="btn" data-act="later">${esc(t('update.later'))}</button><button type="button" class="btn pri" data-act="download">${esc(t('update.download'))}</button></div>`,
  (act) => { closeSheet(); if (act === 'download') download(); });
}

async function download() {
  send({ type: 'download' });
  try { await api.invoke('update_download'); } catch (e) { console.error('update_download', e); send({ type: 'failed' }); }
}

/** `ask: false` (coming back from Android's settings) does not open the settings page again. */
async function install(ask = true) {
  send({ type: 'install' });
  try {
    await api.invoke('update_install', { ask });
    // Android's installer is on screen now; if the user backs out, tapping again reopens it
    send({ type: 'installFailed', error: '' });
  } catch (e) {
    console.error('update_install', e);
    send({ type: 'installFailed', error: errKey(e) });
  }
}

async function tap() {
  if (uiWaiting()) { applyUi(); return; }
  switch (state.phase) {
    case 'available': notesSheet(); break;
    case 'downloading':
      if (await confirmSheet(t('m.update.stopAsk'), '', t('m.update.stop'), true)) {
        send({ type: 'cancel' });
        api.invoke('update_cancel').catch((e) => console.error('update_cancel', e));
      }
      break;
    case 'ready': install(); break;
    case 'checking':
    case 'installing': break;
    default: check(true);
  }
}

export async function initPhoneUpdate() {
  api.listen('update://progress', ({ pct }) => send({ type: 'progress', pct }));
  api.listen('update://ready', () => send({ type: 'ready' }));
  api.listen('update://failed', () => send({ type: 'failed' }));
  // back from Android's "install unknown apps" page: carry on installing
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible' && state.phase === 'ready' && state.error === ALLOW_INSTALL) install(false);
  });
  try {
    const s = await api.invoke('update_settings');
    current = s.version;
    if (s.store) {
      store = true;
      document.getElementById('updrow')?.remove();
      return;
    }
    const readUi = () => uiState().then(setUi);
    onUiReady(readUi);
    readUi();
    if (s.auto) setTimeout(() => check(false), AUTO_CHECK_DELAY);
  } catch (e) {
    console.error('update_settings', e);
  }
}
