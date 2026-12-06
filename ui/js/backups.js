// Settings > Library > Playlist backups: list, back up now, restore, open the folder.
import { t, lang } from './i18n.js';
import { api } from './api.js';
import { esc, icon } from './util.js';
import { confirmBox } from './dialogs.js';

const $ = (id) => document.getElementById(id);
/** Backups shown before "Show all". */
export const SHOWN = 5;

let all = [];
let expanded = false;
let busy = false;
let toast = () => {};

/** "3 playlists · 120 liked songs". */
export function countsText(p, f) {
  return `${t('backup.playlists', { n: p })} · ${t('backup.favorites', { n: f })}`;
}

/** Local date and time of a backup. */
export function whenText(created, l = lang()) {
  return new Date(created * 1000).toLocaleString(l, { dateStyle: 'medium', timeStyle: 'short' });
}

/** What a finished restore says. */
export function restoredText(r) {
  const msg = t('backup.restored', { what: countsText(r.playlists, r.favorites) });
  return r.missing ? `${msg} ${t('backup.restoredMissing', { n: r.missing })}` : msg;
}

/** The backups to show: the newest few, or all. */
export function visible(list, showAll) {
  return showAll ? list : list.slice(0, SHOWN);
}

const reasonText = (r) => t(`backup.reason.${['auto', 'manual', 'restore'].includes(r) ? r : 'auto'}`);
const errText = (e) => t(String((e && e.message) || e));

function paint() {
  const rows = visible(all, expanded);
  $('backuplist').innerHTML = rows.length ? rows.map((b) => `<div class="set-folder bak">${icon('list')}
      <span class="nm">${esc(whenText(b.created))} <span class="bak-why">${esc(reasonText(b.reason))}</span></span>
      <span class="ct">${esc(countsText(b.playlists, b.favorites))}</span>
      <button class="btn" type="button" data-bak="${esc(b.file)}"${busy ? ' disabled' : ''}>${esc(t('backup.restore'))}</button>
    </div>`).join('') : `<p class="set-sub">${esc(t('backup.none'))}</p>`;
  $('backupall').hidden = expanded || all.length <= SHOWN;
  $('backupall').textContent = t('backup.showAll', { n: all.length });
  for (const id of ['backupnow', 'backupfile']) $(id).disabled = busy;
}

/** Re-reads the list (Settings opened on Library, or after a change). */
export async function refreshBackups() {
  try {
    all = (await api.invoke('backup_list')) || [];
  } catch (e) {
    console.error('backup_list', e);
    all = [];
  }
  paint();
}

async function run(job) {
  if (busy) return;
  busy = true;
  $('backupmsg').textContent = '';
  paint();
  try {
    await job();
  } catch (e) {
    $('backupmsg').textContent = errText(e);
    toast(errText(e), { icon: 'x', autoHide: 6000 });
  } finally {
    busy = false;
    await refreshBackups();
  }
}

function backupNow() {
  return run(async () => {
    await api.invoke('backup_now');
    $('backupmsg').textContent = t('backup.done');
  });
}

async function restore(args, text) {
  const ok = await confirmBox({ title: t('backup.confirmTitle'), text, ok: t('backup.restore') });
  if (!ok) return;
  await run(async () => {
    const r = await api.invoke('backup_restore', args);
    const msg = restoredText(r);
    $('backupmsg').textContent = msg;
    toast(msg, { icon: 'check', autoHide: 6000 });
  });
}

async function pickFile() {
  const tauri = globalThis.__TAURI__;
  const opts = { multiple: false, directory: false, filters: [{ name: t('backup.pickFilter'), extensions: ['json'] }] };
  if (tauri && tauri.dialog) return tauri.dialog.open(opts);
  if (tauri) return tauri.core.invoke('plugin:dialog|open', { options: opts });
  return prompt(t('import.promptPath'));
}

async function restoreFile() {
  let picked;
  try {
    picked = await pickFile();
  } catch (e) {
    $('backupmsg').textContent = errText(e);
    return;
  }
  const path = Array.isArray(picked) ? picked[0] : picked;
  if (path) restore({ path }, t('backup.confirmFileText'));
}

export function initBackups({ toast: showToast }) {
  toast = showToast;
  $('backupnow').onclick = backupNow;
  $('backupfile').onclick = restoreFile;
  $('backupall').onclick = () => { expanded = true; paint(); };
  $('backupfolder').onclick = () => api.invoke('backup_open_folder').catch((e) => {
    console.error('backup_open_folder', e);
    toast(t('settings.openFailed'), { icon: 'x', autoHide: 5000 });
  });
  $('backuplist').addEventListener('click', (e) => {
    const b = e.target.closest('[data-bak]');
    if (!b || busy) return;
    const item = all.find((x) => x.file === b.dataset.bak);
    if (item) restore({ file: item.file }, t('backup.confirmText', { when: whenText(item.created) }));
  });
}

/** Language changed: redraw with the new words. */
export function backupsLanguageChanged() {
  $('backupmsg').textContent = '';
  paint();
}
