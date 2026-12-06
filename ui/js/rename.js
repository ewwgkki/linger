// Tidy file names: preview "old -> new" for songs or a folder, rename the checked ones, undo the last batch.
import { t } from './i18n.js';
import { api } from './api.js';
import { esc } from './util.js';

const $ = (id) => document.getElementById(id);
let ctx = null;
let rows = [];
let busy = false;
let toast = () => {};

/** Counts for the dialog: how many can be renamed and how many stay as they are. */
export function summary(list) {
  const ready = list.filter((r) => !r.skip).length;
  return { ready, kept: list.length - ready };
}

/** Message after renaming or undoing. */
export function resultText(out, undo = false) {
  const head = t(undo ? 'rename.undone' : 'rename.done', { n: out.renamed });
  return out.failed.length ? `${head} ${t('rename.someFailed', { n: out.failed.length })}` : head;
}

function paint() {
  const checked = rows.filter((r) => r.on).length;
  const { ready, kept } = summary(rows);
  $('renamesum').textContent = rows.length
    ? t('rename.summary', { n: ready }) + (kept ? ' ' + t('rename.kept', { n: kept }) : '')
    : t('rename.nothing');
  $('renamelist').innerHTML = rows.map((r, i) => `<label class="rn-row${r.skip ? ' off' : ''}">
      <input type="checkbox" data-rn="${i}"${r.on ? ' checked' : ''}${r.skip ? ' disabled' : ''}>
      <span class="rn-names"><span class="rn-old">${esc(r.old)}</span><span class="rn-new">${r.skip ? esc(t(r.skip)) : '→ ' + esc(r.new)}</span></span>
    </label>`).join('');
  $('renameok').disabled = busy || !checked;
  $('renameok').textContent = t('rename.apply', { n: checked });
}

/** Opens the preview for songs `ids` or folder `root`. */
export async function openRename({ ids = null, root = null }) {
  try {
    const list = await api.invoke('rename_preview', { ids, root });
    rows = (list || []).map((r) => ({ ...r, on: !r.skip }));
  } catch (e) {
    console.error('rename_preview', e);
    toast(t('rename.previewFailed'), { icon: 'x', autoHide: 6000 });
    return;
  }
  // songs already named well go last, so the changes are what the list starts with
  rows.sort((a, b) => Number(!!a.skip) - Number(!!b.skip));
  busy = false;
  paint();
  $('renamedlg').showModal();
}

async function apply() {
  const ids = rows.filter((r) => r.on && !r.skip).map((r) => r.id);
  if (!ids.length || busy) return;
  busy = true;
  paint();
  try {
    const out = await api.invoke('rename_apply', { ids });
    $('renamedlg').close();
    await ctx.reloadLibrary();
    toast(resultText(out), { icon: out.failed.length ? 'x' : 'check', autoHide: 8000 });
    refreshUndo();
  } catch (e) {
    console.error('rename_apply', e);
    toast(t('rename.failedAll'), { icon: 'x', autoHide: 6000 });
  } finally {
    busy = false;
    if ($('renamedlg').open) paint();
  }
}

/** Shows or hides "Undo last rename" in Settings > Library. */
export async function refreshUndo() {
  let last = null;
  try { last = await api.invoke('rename_last'); } catch (e) { console.error('rename_last', e); }
  $('renameundorow').hidden = !last;
  if (last) $('renameundoinfo').textContent = t('rename.lastBatch', { n: last.count, when: new Date(last.created * 1000).toLocaleString() });
}

async function undo() {
  try {
    const out = await api.invoke('rename_undo');
    await ctx.reloadLibrary();
    toast(resultText(out, true), { icon: out.failed.length ? 'x' : 'check', autoHide: 8000 });
  } catch (e) {
    console.error('rename_undo', e);
    toast(t(String(e).startsWith('rename.') ? String(e) : 'rename.failedAll'), { icon: 'x', autoHide: 6000 });
  }
  refreshUndo();
}

export function initRename(c, { toast: showToast }) {
  ctx = c;
  toast = showToast;
  $('renamelist').addEventListener('change', (e) => {
    const b = e.target.closest('[data-rn]');
    if (!b) return;
    rows[+b.dataset.rn].on = b.checked;
    paint();
  });
  $('renameok').onclick = apply;
  $('renamecancel').onclick = () => $('renamedlg').close();
  $('renamex').onclick = () => $('renamedlg').close();
  $('renameundo').onclick = undo;
}
