// Phone: find lyrics (for the playing song) and covers (for any song) by hand, in the bottom sheet.
// Mirrors the desktop lyrics dialog (lyricsearch.js) and cover dialog (coversearch.js).
import { api } from '../api.js';
import { t } from '../i18n.js';
import { esc, mmss } from '../util.js';
import { ly, choose } from '../lyrics.js';
import { searchArgs } from '../lyricsmodel.js';
import { albumMates, coverTargets, uniqueCovers, coverArgs } from '../covermodel.js';
import { $, icon, cover, toast, openSheet, closeSheet } from './ui.js';

const errText = (e, fallback) => {
  const k = String((e && e.message) || e);
  return t(/^(lyrics|cover)\./.test(k) ? k : fallback);
};

function form(id, title, artist, tLabel, aLabel) {
  return `<form class="fd-form" id="${id}">
    <input class="sh-input" name="t" autocomplete="off" spellcheck="false" placeholder="${esc(t(tLabel))}" value="${esc(title)}">
    <input class="sh-input" name="a" autocomplete="off" spellcheck="false" placeholder="${esc(t(aLabel))}" value="${esc(artist)}">
    <button type="submit" class="btn pri">${icon('search')}<span>${esc(t('lyrics.searchGo'))}</span></button>
  </form><p class="fd-msg" id="fdmsg" hidden></p>`;
}
const say = (msg, bad = false) => {
  const el = $('fdmsg');
  if (!el) return;
  el.textContent = msg;
  el.hidden = !msg;
  el.classList.toggle('bad', bad);
};

// ---------- lyrics ----------
const lySource = (s) => (s === 'netease' || s === 'lrclib' ? t(`lyrics.src.${s}`) : s);

/** Search sheet for the playing song's lyrics; a tap on a result replaces them. */
export function openLyricFinder(s) {
  const id = ly.id;
  if (!id || !s || s.id !== id) return;
  let results = [], seq = 0, busy = false;
  const el = openSheet(`<div class="sh-head">${cover(s)}<span class="t"><b>${esc(t('m.findLyrics'))}</b><span>${esc(s.t)}</span></span></div>
    ${form('fdly', s.t, s.a || '', 'lyrics.fTitle', 'lyrics.fArtist')}<div class="fd-list" id="fdres"></div>`, (act) => {
    const r = results[+act];
    if (!r || busy) return 'keep';
    busy = true;
    say(t('lyrics.applying'));
    choose(r.source, r.ext_id).then(() => { if (ly.id === id) { closeSheet(); toast(t('m.lyricsChanged')); } })
      .catch((e) => say(errText(e, 'lyrics.netError'), true)).finally(() => { busy = false; });
    return 'keep';
  });
  const show = () => {
    $('fdres').innerHTML = results.map((r, i) => `<button type="button" class="fd-row" data-act="${i}">
      <span class="fd-main"><b>${esc(r.title)}</b><small>${esc([r.artist, r.album].filter(Boolean).join(' · '))}</small></span>
      <span class="fd-meta"><span class="fd-tag${r.synced ? ' on' : ''}">${esc(t(r.synced ? 'lyrics.synced' : 'lyrics.unsynced'))}</span><small>${esc(lySource(r.source))} · ${esc(mmss(r.dur))}</small></span>
    </button>`).join('');
  };
  const search = async () => {
    const me = ++seq, f = el.querySelector('#fdly');
    results = []; show(); say(t('lyrics.searching'));
    let found;
    try { found = await api.invoke('lyrics_search', searchArgs(id, f.t.value, f.a.value)); } catch (e) { if (me === seq) say(errText(e, 'lyrics.netError'), true); return; }
    if (me !== seq || !$('fdres')) return;
    results = [...(found || [])].sort((a, b) => Number(!!b.synced) - Number(!!a.synced));
    show();
    say(results.length ? '' : t('lyrics.noResults'));
  };
  el.querySelector('#fdly').onsubmit = (e) => { e.preventDefault(); document.activeElement.blur(); search(); };
  search();
}

// ---------- covers ----------
const cvSource = (s) => (s === 'netease' || s === 'itunes' ? t(`cover.src.${s}`) : s);

/**
 * Search sheet for a song's cover. `songs` is the library (for the album's other songs);
 * `changed()` reloads the library once a cover was picked or restored.
 */
export function openCoverFinder(s, songs, changed) {
  if (!s) return;
  const mates = albumMates(songs, s);
  let hits = [], seq = 0, busy = false, whole = mates.length > 1;
  const reset = mates.some((x) => x.pc === 4);
  const el = openSheet(`<div class="sh-head">${cover(s)}<span class="t"><b>${esc(t('cover.search'))}</b><span>${esc([s.t, s.b].filter(Boolean).join(' · '))}</span></span></div>
    ${form('fdcv', s.b || s.t, s.a || '', 'cover.fTitle', 'cover.fArtist')}
    ${mates.length > 1 ? `<label class="fd-all"><input type="checkbox" id="fdall" checked><span>${esc(t('cover.wholeAlbum', { album: s.b, n: mates.length }))}</span></label>` : ''}
    <div class="fd-grid" id="fdres"></div>
    ${reset ? `<button type="button" class="sh-item" data-act="reset">${icon('refresh')}<span>${esc(t('cover.reset'))}</span></button>` : ''}
    <p class="fd-note">${esc(t('cover.note'))}</p>`, (act) => {
    if (busy) return 'keep';
    const ids = coverTargets(mates, whole);
    const run = act === 'reset'
      ? api.invoke('cover_reset', { ids: mates.map((x) => x.id) }).then(() => t('cover.resetDone'))
      : hits[+act] ? (say(t('cover.applying')), api.invoke('cover_choose', { ids, source: hits[+act].source, url: hits[+act].url })
        .then(() => (ids.length > 1 ? t('cover.doneMany', { n: ids.length }) : t('cover.done')))) : null;
    if (!run) return 'keep';
    busy = true;
    run.then(async (msg) => { closeSheet(); await changed(); toast(msg); })
      .catch((e) => say(errText(e, 'cover.netError'), true)).finally(() => { busy = false; });
    return 'keep';
  });
  const all = el.querySelector('#fdall');
  if (all) all.onchange = () => { whole = all.checked; };
  const show = () => {
    $('fdres').innerHTML = hits.map((h, i) => `<button type="button" class="fd-cv" data-act="${i}">
      <img src="${esc(h.preview)}" alt=""><b>${esc(h.album || h.title)}</b><small>${esc([h.artist, cvSource(h.source)].filter(Boolean).join(' · '))}</small>
    </button>`).join('');
  };
  const search = async () => {
    const me = ++seq, f = el.querySelector('#fdcv');
    hits = []; show(); say(t('cover.searching'));
    let found;
    try { found = await api.invoke('cover_search', coverArgs(f.t.value, f.a.value)); } catch (e) { if (me === seq) say(errText(e, 'cover.netError'), true); return; }
    if (me !== seq || !$('fdres')) return;
    hits = uniqueCovers(found);
    show();
    say(hits.length ? '' : t('cover.noResults'));
  };
  el.querySelector('#fdcv').onsubmit = (e) => { e.preventDefault(); document.activeElement.blur(); search(); };
  search();
}
