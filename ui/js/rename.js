// Tidy file names: preview "old -> new" for songs or a folder, rename the checked ones, undo the last batch.
import { t } from './i18n.js';
import { api } from './api.js';
import { esc } from './util.js';

const $ = (id) => document.getElementById(id);
let ctx = null;
let rows = [];
/** What the preview was opened for, and the names typed by hand (song id -> file name without extension). */
let target = { ids: null, root: null };
let names = {};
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

/** The file name without its extension. */
export function stemOf(file, ext) {
  return ext && file.toLowerCase().endsWith('.' + ext.toLowerCase()) ? file.slice(0, -ext.length - 1) : file;
}

/** The typed names after editing row `id`: an empty name or the suggestion itself drops the typed one. */
export function withTyped(typed, id, value, suggested) {
  const next = { ...typed };
  const v = value.trim();
  if (!v || (v === suggested && !(id in typed))) delete next[id];
  else next[id] = v;
  return next;
}

const SHARED = 'rename.shared';

function newCell(r, i) {
  if (r.editing) {
    return `<input class="rn-edit" type="text" spellcheck="false" data-rne="${i}" value="${esc(r.draft)}" aria-label="${esc(t('rename.typeName'))}">`;
  }
  const text = r.skip ? esc(t(r.skip)) + (r.custom && r.new ? ' · ' + esc(r.new) : '') : '→ ' + esc(r.new);
  return `<span class="rn-new">${text}${r.custom ? ` <span class="rn-tag">${esc(t('rename.typed'))}</span>` : ''}</span>`;
}

function tools(r, i) {
  if (r.skip === SHARED || r.editing) return '';
  const reset = r.custom
    ? `<button class="icon-btn sm" type="button" data-rnreset="${i}" title="${esc(t('rename.useSuggested'))}" aria-label="${esc(t('rename.useSuggested'))}"><svg class="i"><use href="#i-refresh"/></svg></button>`
    : '';
  return `<span class="rn-tools">${reset}<button class="icon-btn sm" type="button" data-rnedit="${i}" title="${esc(t('rename.edit'))}" aria-label="${esc(t('rename.edit'))}"><svg class="i"><use href="#i-edit"/></svg></button></span>`;
}

function paint() {
  const checked = rows.filter((r) => r.on).length;
  const { ready, kept } = summary(rows);
  $('renamesum').textContent = rows.length
    ? t('rename.summary', { n: ready }) + (kept ? ' ' + t('rename.kept', { n: kept }) : '')
    : t('rename.nothing');
  $('renamelist').innerHTML = rows.map((r, i) => `<label class="rn-row${r.skip ? ' off' : ''}${r.editing ? ' editing' : ''}">
      <input type="checkbox" data-rn="${i}"${r.on ? ' checked' : ''}${r.skip ? ' disabled' : ''}>
      <span class="rn-names"><span class="rn-old">${esc(r.old)}</span>${newCell(r, i)}</span>${tools(r, i)}
    </label>`).join('');
  const edit = $('renamelist').querySelector('.rn-edit');
  if (edit && document.activeElement !== edit) {
    edit.focus();
    edit.select();
  }
  $('renameok').disabled = busy || !checked;
  $('renameok').textContent = t('rename.apply', { n: checked });
}

/** Opens the preview for songs `ids` or folder `root`. */
export async function openRename({ ids = null, root = null }) {
  target = { ids, root };
  names = {};
  try {
    const list = await api.invoke('rename_preview', { ids, root, names });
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

/** Checks the typed names again with the backend (free, safe, not taken) and keeps the list order. */
async function recheck(editedId) {
  let list;
  try {
    list = await api.invoke('rename_preview', { ...target, names });
  } catch (e) {
    console.error('rename_preview', e);
    toast(t('rename.previewFailed'), { icon: 'x', autoHide: 6000 });
    return;
  }
  const byId = new Map((list || []).map((r) => [r.id, r]));
  rows = rows.map((r) => {
    const n = byId.get(r.id);
    if (!n) return r;
    const on = r.id === editedId ? !n.skip : r.on && !n.skip;
    return { ...n, on };
  });
  paint();
}

function startEdit(i) {
  rows.forEach((r) => { r.editing = false; });
  const r = rows[i];
  r.editing = true;
  r.draft = r.new ? stemOf(r.new, r.ext) : stemOf(r.old, r.ext);
  paint();
}

async function finishEdit(i, keep) {
  const r = rows[i];
  if (!r || !r.editing) return;
  r.editing = false;
  if (!keep) { paint(); return; }
  const input = $('renamelist').querySelector(`[data-rne="${i}"]`);
  const value = input ? input.value : r.draft;
  const suggested = r.custom ? null : stemOf(r.new || '', r.ext);
  const next = withTyped(names, r.id, value, suggested);
  if (JSON.stringify(next) === JSON.stringify(names)) { paint(); return; }
  names = next;
  await recheck(r.id);
}

async function apply() {
  const ids = rows.filter((r) => r.on && !r.skip).map((r) => r.id);
  if (!ids.length || busy) return;
  busy = true;
  paint();
  try {
    const typed = Object.fromEntries(Object.entries(names).filter(([id]) => ids.includes(id)));
    const out = await api.invoke('rename_apply', { ids, names: typed });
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
  const list = $('renamelist');
  list.addEventListener('click', (e) => {
    const ed = e.target.closest('[data-rnedit]');
    const rs = e.target.closest('[data-rnreset]');
    if (e.target.closest('.rn-edit')) { e.preventDefault(); return; }
    if (!ed && !rs) return;
    e.preventDefault();
    if (ed) startEdit(+ed.dataset.rnedit);
    else {
      const r = rows[+rs.dataset.rnreset];
      names = withTyped(names, r.id, '', null);
      recheck(r.id);
    }
  });
  list.addEventListener('keydown', (e) => {
    const inp = e.target.closest('[data-rne]');
    if (!inp) return;
    if (e.key === 'Enter') { e.preventDefault(); finishEdit(+inp.dataset.rne, true); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); finishEdit(+inp.dataset.rne, false); }
  });
  list.addEventListener('focusout', (e) => {
    const inp = e.target.closest('[data-rne]');
    if (inp) finishEdit(+inp.dataset.rne, true);
  });
  list.addEventListener('change', (e) => {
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
