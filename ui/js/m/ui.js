// Phone UI helpers: covers, the bottom sheet, toasts, long press. No app state here.
import { esc, coverUrl } from '../util.js';
import { t } from '../i18n.js';

export const $ = (id) => document.getElementById(id);
export const icon = (id) => `<svg class="i"><use href="#i-${id}"/></svg>`;

function hash(s) {
  let h = 2166136261;
  for (const c of String(s || '')) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
  return h >>> 0;
}

/** Placeholder colour class for a name (album, playlist): the same name always gets the same colour. */
export const tint = (name) => 'g' + (hash(name) % 8);

/** Cover of song `s` (or null): its picture, else a coloured square with a note. */
export function cover(s, cls = '') {
  const url = s && coverUrl(s);
  const img = url ? `<img src="${esc(url)}" alt="" loading="lazy" decoding="async">` : icon('note');
  return `<span class="cv ${tint(s ? s.b || s.t : '')} ${cls}">${img}</span>`;
}

/** Cover for a group of songs: the first one that has a picture. */
export function groupCover(songs, name, cls = '') {
  const s = songs.find((x) => x.pc);
  return s ? cover(s, cls) : `<span class="cv ${tint(name)} ${cls}">${icon('note')}</span>`;
}

// ---------- toast ----------
let toastTimer = 0;
export function toast(text, ms = 3200, action = null) {
  const el = $('toast');
  el.textContent = text;
  // `action` ({ label, run }): a link at the end of the notice
  if (action) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'toast-act';
    b.textContent = action.label;
    b.onclick = () => { clearTimeout(toastTimer); el.hidden = true; action.run(); };
    el.append(b);
  }
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.hidden = true; }, ms);
}

// ---------- bottom sheet ----------
let onPick = null;
let onClose = null;
export const sheetOpen = () => !$('sheet').hidden;

/**
 * Opens the sheet with `html` (inside a scrollable body). Clicks on `[data-act]` call
 * `pick(act, el)`; the sheet closes first unless `pick` returns 'keep'.
 */
export function openSheet(html, pick, { closed } = {}) {
  closeSheet();
  const el = $('sheet');
  el.innerHTML = `<div class="grab"></div><div class="sheet-body">${html}</div>`;
  el.hidden = false;
  $('scrim').hidden = false;
  onPick = pick;
  onClose = closed || null;
  return el;
}

export function closeSheet() {
  const el = $('sheet');
  if (el.hidden) return;
  el.hidden = true;
  $('scrim').hidden = true;
  el.innerHTML = '';
  onPick = null;
  const c = onClose;
  onClose = null;
  if (c) c();
}

export function initSheet() {
  $('scrim').onclick = closeSheet;
  $('sheet').addEventListener('click', (e) => {
    const b = e.target.closest('[data-act]');
    if (!b || !onPick) return;
    const pick = onPick;
    if (pick(b.dataset.act, b) !== 'keep') closeSheet();
  });
  // drag the grab handle down to close
  let y0 = null;
  $('sheet').addEventListener('touchstart', (e) => { y0 = e.target.closest('.grab, .sh-head, .sh-title') ? e.touches[0].clientY : null; }, { passive: true });
  $('sheet').addEventListener('touchend', (e) => { if (y0 != null && e.changedTouches[0].clientY - y0 > 60) closeSheet(); y0 = null; });
}

/** One sheet row. */
export const item = (act, ic, label, extra = '') => `<button type="button" class="sh-item ${extra}" data-act="${esc(act)}">${icon(ic)}<span>${esc(label)}</span></button>`;

/** Asks for a name; resolves to the trimmed text, or null when cancelled. */
export function promptName(title, value = '') {
  return new Promise((resolve) => {
    let done = false;
    const finish = (v) => { if (!done) { done = true; resolve(v); } };
    const el = openSheet(`<div class="sh-title">${esc(title)}</div>
      <form id="shform"><input class="sh-input" id="shname" maxlength="100" autocomplete="off" placeholder="${esc(t('playlist.namePlaceholder'))}">
      <div class="sh-acts"><button type="button" class="btn" data-act="cancel">${esc(t('dlg.cancel'))}</button><button type="submit" class="btn pri">${esc(t('m.ok'))}</button></div></form>`,
    (act) => { if (act === 'cancel') finish(null); }, { closed: () => finish(null) });
    const input = el.querySelector('#shname');
    input.value = value;
    el.querySelector('#shform').onsubmit = (e) => {
      e.preventDefault();
      const v = input.value.trim();
      if (!v) return;
      finish(v);
      closeSheet();
    };
    setTimeout(() => { input.focus(); input.select(); }, 60);
  });
}

/** Yes/no question; resolves true when confirmed. */
export function confirmSheet(title, text, okLabel, danger = false) {
  return new Promise((resolve) => {
    let done = false;
    const finish = (v) => { if (!done) { done = true; resolve(v); } };
    openSheet(`<div class="sh-title">${esc(title)}</div><p class="sh-text">${esc(text)}</p>
      <div class="sh-acts"><button type="button" class="btn" data-act="no">${esc(t('dlg.cancel'))}</button><button type="button" class="btn ${danger ? 'danger' : 'pri'}" data-act="yes">${esc(okLabel)}</button></div>`,
    (act) => finish(act === 'yes'), { closed: () => finish(false) });
  });
}

/**
 * Long press (or right click) on elements matching `selector` inside `root` calls `fn(el)`.
 * The click that ends a long press is swallowed.
 */
export function onLongPress(root, selector, fn) {
  let timer = 0, start = null, fired = false;
  const cancel = () => { clearTimeout(timer); timer = 0; start = null; };
  root.addEventListener('pointerdown', (e) => {
    const el = e.target.closest(selector);
    fired = false;
    if (!el || e.button > 0) return;
    start = { x: e.clientX, y: e.clientY };
    timer = setTimeout(() => {
      fired = true;
      timer = 0;
      if (navigator.vibrate) navigator.vibrate(12);
      fn(el);
    }, 480);
  });
  root.addEventListener('pointermove', (e) => {
    if (start && Math.hypot(e.clientX - start.x, e.clientY - start.y) > 10) cancel();
  });
  root.addEventListener('pointerup', cancel);
  root.addEventListener('pointercancel', cancel);
  root.addEventListener('scroll', cancel, true);
  root.addEventListener('click', (e) => { if (fired) { e.stopPropagation(); e.preventDefault(); fired = false; } }, true);
  root.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    const el = e.target.closest(selector);
    if (el && !fired && !timer) fn(el); // mouse right click; a touch long press already fired
  });
}
