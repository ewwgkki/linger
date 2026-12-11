// Song list view: hero, sort toolbar, virtual list of rows. Also shared view helpers.
import { t } from '../i18n.js';
import { esc, mmss, hm, norm, fmtLabel, playable, coverUrl, icon } from '../util.js';
import { selectSongs, info } from '../library.js';
import { mountVList } from '../vlist.js';
import { isScopedPage, pageQualityOptions } from '../filters.js';
import { isSaved } from '../playlists.js';

export const QUALITIES = [
  { k: 'lossless', color: '--q-lossless' },
  { k: 'high', color: '--q-high' },
  { k: 'std', color: '--q-std' },
  { k: 'low', color: '--q-low' },
];
export const qLabel = (k) => t('q.' + k);

/** Highlights the search match when normalization kept the length (as in the web version). */
export function hl(text, q) {
  if (!q) return esc(text);
  const n = norm(text), i = n.indexOf(q);
  if (i < 0 || n.length !== text.length) return esc(text);
  return esc(text.slice(0, i)) + '<mark>' + esc(text.slice(i, i + q.length)) + '</mark>' + esc(text.slice(i + q.length));
}

export const withCover = (list) => list.find((s) => s.pc);

/** Cover image, or a symbol icon when there is none (or it fails to load). */
export function art(s, kind = 'note', cls = '') {
  const u = coverUrl(s);
  return `<span class="art ${cls}" aria-hidden="true">${icon(kind)}${u ? `<img src="${esc(u)}" alt="" loading="lazy" decoding="async">` : ''}</span>`;
}

export function badges(s) {
  const q = info(s).q;
  const txt = q === 'lossless' ? t('q.badgeLossless') : s.br + 'k';
  return `<span class="badge fmt">${esc(fmtLabel(s))}</span><span class="badge" style="background:var(${QUALITIES.find((x) => x.k === q).color})" title="${esc(qLabel(q))}">${esc(txt)}</span>`;
}

export const artistName = (a) => a || t('song.unknownArtist');
// Android's shared storage is /storage/emulated/0: call it what the phone calls it
export const rootLabel = (r) => (!r ? '' : r.path === '/storage/emulated/0' ? t('root.phone') : r.path.split(/[\\/]/).filter(Boolean).pop() || r.path);

/** Absolute path of a song, using the root's separator style. */
export function fullPath(roots, s) {
  const r = roots.find((x) => x.id === s.r);
  if (!r) return s.p;
  const sep = r.path.includes('\\') ? '\\' : '/';
  const base = /[\\/]$/.test(r.path) ? r.path : r.path + sep;
  return base + s.p.split('/').join(sep);
}

/** The only removable filter: the search text. */
export function chips(ctx) {
  const q = ctx.state.q.trim();
  return q ? `<div class="chips"><button class="chip" data-clear="q">${esc(t('chip.search', { q }))}<span>&times;</span></button></div>` : '';
}

/** Quality filter inside a folder, artist, album or list. */
export function pageQualityBar(list, active) {
  const opts = pageQualityOptions(list, active);
  if (!opts.length) return '';
  return `<div class="seg pageq" role="group" aria-label="${esc(t('filter.quality'))}">${opts.map(({ k, n }) =>
    `<button type="button" data-pageq="${k || ''}" aria-pressed="${(active || null) === k}">${esc(k ? qLabel(k) : t('filter.all'))} <small>${n}</small></button>`).join('')}</div>`;
}

export const toolbarLeft = (bar, chip) => (bar || chip ? `<div class="tool-l">${bar}${chip}</div>` : '<span></span>');

export function emptyLibrary() {
  return `<div class="empty">${icon('disc')}<h2>${esc(t('empty.libTitle'))}</h2><p>${esc(t('empty.libText'))}</p>` +
    `<button class="btn primary lg" type="button" data-open-settings>${icon('folder')}${esc(t('empty.addFolder'))}</button></div>`;
}

const joinNames = (names, max) => names.slice(0, max).join(t('list.sep')) + (names.length > max ? t('list.etc') : '');

export const SORTS = [['a', 'sort.artist'], ['t', 'sort.title'], ['b', 'sort.album'], ['s', 'sort.duration'], ['br', 'sort.quality']];
/** Random order: songs, folders and lists (not artist / album pages). */
export const RANDOM = ['r', 'sort.random'];

/** Kai's button order: title, date added (or favorited), random, artist, album, quality, length.
 *  Track number (album) and custom order (playlist) stay first. */
const ORDER = ['t', 'fa', 'ad', 'r', 'a', 'b', 'br', 's'];
export const inOrder = (sorts) => sorts.slice().sort((x, y) => (ORDER.indexOf(x[0]) + 1 || 0) - (ORDER.indexOf(y[0]) + 1 || 0));

/** One sort button; `attr` is data-sort or data-psort. Random has no arrow and a "click again" tip. */
export const sortBtn = (attr, [c, k], col, dir) => `<button ${attr}="${c}" aria-pressed="${col === c}" data-dir="${c === 'r' ? '' : dir > 0 ? '↑' : '↓'}"${
  c === 'r' ? ` title="${esc(t('sort.reshuffle'))}"` : ''}>${esc(t(k))}</button>`;

/** Row height from CSS (72px, 64px on narrow windows). */
export const rowHeight = () => parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--row-h')) || 72;

/**
 * One song row. Playlist rows may be `missing` (file gone from the library).
 * `grip`: a drag handle in front (playlist pages in custom order).
 */
export function rowHtml(ctx, s, q, grip = false) {
  const { state, caps } = ctx;
  const ok = playable(s, caps);
  const artist = s.a ? `<button class="link" data-artist="${esc(s.a)}">${hl(s.a, q)}</button>` : `<span class="unk">${esc(t('song.unknownArtist'))}</span>`;
  const album = s.b && state.album == null
    ? `<button class="link" data-album="${esc(s.b)}">${t('song.album', { b: hl(s.b, q) })}</button><span class="sep">-</span>` : '';
  const why = s.missing ? t('playlist.missingTip') : !s.av ? t('song.offline') : !ok ? t('song.needFfmpeg', { fmt: fmtLabel(s) }) : '';
  const sel = !!(ctx.sel && ctx.sel.ids.has(s.id));
  const cls = `song${grip ? ' has-grip' : ''}${s.id === ctx.nowId ? ' now' : ''}${s.av ? '' : ' off'}${s.missing ? ' missing' : ''}${sel ? ' sel' : ''}`;
  const saved = isSaved(s.id);
  const heart = s.missing ? '' : `<button class="rbtn heart${saved ? ' on' : ''}" type="button" data-heart="${esc(s.id)}" aria-pressed="${saved}" aria-label="${esc(t('menu.saveTo'))}" title="${esc(t('menu.saveTo'))}">${icon(saved ? 'heart-f' : 'heart')}</button>`;
  const full = s.missing ? '' : `<button class="rbtn np-go" type="button" data-fullscreen aria-label="${esc(t('np.fullLyrics'))}" title="${esc(t('np.fullLyrics'))}">${icon('expand')}</button>`;
  const play = ok
    ? `<button class="rbtn play" type="button" data-play="${esc(s.id)}" aria-label="${esc(t('song.playAria', { t: s.t }))}" title="${esc(t('song.play'))}">`
    : `<button class="rbtn play" type="button" disabled aria-label="${esc(why)}" title="${esc(why)}">`;
  const row = `<div class="${cls}" data-id="${esc(s.id)}" tabindex="0" role="button"${why ? ` title="${esc(why)}"` : ''}>
    ${grip ? gripHtml() : ''}${art(s)}
    <div class="s-main">
      <div class="s-l1"><span class="eq"><i></i><i></i><i></i></span>${s.n && state.album != null ? `<span class="tn">${String(s.n).padStart(2, '0')}</span>` : ''}<span class="t">${hl(s.t, q)}</span>${s.missing ? `<span class="lost">${esc(t('playlist.missing'))}</span>` : badges(s)}</div>
      <div class="s-l2">${album}${artist}</div>
    </div>
    <div class="s-right">
      ${full}${heart}<span class="dur">${mmss(s.s)}</span>
      ${play}<svg class="i f" viewBox="0 0 24 24"><circle cx="12" cy="12" r="11"/><path d="M10 8.2v7.6a.6.6 0 0 0 .9.5l6-3.8a.6.6 0 0 0 0-1l-6-3.8a.6.6 0 0 0-.9.5z" fill="var(--surface)"/></svg></button>
    </div></div>`;
  return row;
}

/** Drag handle for reorderable rows (see reorder.js). */
export const gripHtml = () => `<button class="grip" type="button" data-grip aria-label="${esc(t('reorder.handle'))}" title="${esc(t('reorder.handle'))}">${icon('grip')}</button>`;

/** Renders the songs page into `el`. Returns { list, vlist, refresh() }. */
export function renderSongs(el, ctx) {
  const { state, lib, caps } = ctx;
  const q = norm(state.q.trim());
  const list = selectSongs(lib.songs, state);
  if (!lib.songs.length) {
    el.innerHTML = emptyLibrary();
    return { list, vlist: null, refresh() {} };
  }
  const secs = list.reduce((a, s) => a + s.s, 0);
  const playableCount = list.filter((s) => playable(s, caps)).length;
  const acts = `<div class="hero-acts">
      <button class="btn primary lg" type="button" id="playall" ${playableCount ? '' : 'disabled'}>${icon('play', 'f')}${esc(t('hero.play'))}</button>
      <button class="btn lg" type="button" id="shuffleall" ${playableCount ? '' : 'disabled'}>${icon('shuffle')}${esc(t('hero.shuffle'))}</button>
      ${playableCount < list.length ? `<span class="hint">${esc(t('hero.unplayable', { n: list.length - playableCount }))}</span>` : ''}
    </div>`;
  const songsMeta = `${esc(t('meta.songs', { n: list.length }))} · ${esc(hm(secs))}`;
  let hero;
  if (state.album != null) {
    const arts = [...new Set(list.map((s) => s.a).filter(Boolean))];
    const links = arts.slice(0, 3).map((a) => `<button data-artist="${esc(a)}">${esc(a)}</button>`).join(esc(t('list.sep'))) + (arts.length > 3 ? esc(t('list.etc')) : '');
    hero = `<section class="hero has-cv">${art(withCover(list), 'disc', 'lg')}<div class="hero-txt"><span class="kicker">${esc(t('hero.album'))}</span><h1>${esc(state.album)}</h1>
      <div class="meta">${links}${arts.length ? ' · ' : ''}${songsMeta}</div>${acts}</div></section>`;
  } else if (state.artist != null) {
    const albums = new Set(list.map((s) => s.b).filter(Boolean)).size;
    hero = `<section class="hero has-cv">${art(withCover(list), 'mic', 'lg round')}<div class="hero-txt"><span class="kicker">${esc(t('hero.artist'))}</span><h1>${esc(artistName(state.artist))}</h1>
      <div class="meta">${esc(t('meta.songs', { n: list.length }))}${albums ? ' · ' + esc(t('meta.albums', { n: albums })) : ''} · ${esc(hm(secs))}</div>${acts}</div></section>`;
  } else if (state.root != null) {
    const r = lib.roots.find((x) => x.id === state.root);
    hero = `<section class="hero"><div class="hero-txt"><span class="kicker">${esc(t('hero.folder'))}</span><h1>${esc(rootLabel(r))}</h1>
      <div class="meta">${songsMeta}</div>${acts}</div></section>`;
  } else {
    const title = state.quality ? qLabel(state.quality) : q ? t('hero.search') : t('hero.allSongs');
    hero = `<section class="hero"><div class="hero-txt"><span class="kicker">${esc(t('hero.songs'))}</span><h1>${esc(title)}</h1>
      <div class="meta">${songsMeta}</div>${acts}</div></section>`;
  }
  const { col, dir } = state.sort;
  const sorts = state.album != null ? [['n', 'sort.track'], ...SORTS.filter((x) => x[0] !== 'b')]
    : state.artist != null ? SORTS
    : state.root != null ? [...SORTS, ['fa', 'sort.dateAdded'], RANDOM] : [...SORTS, RANDOM];
  const bar = isScopedPage(state) ? pageQualityBar(selectSongs(lib.songs, { ...state, pageQ: null }), state.pageQ) : '';
  hero += `<div class="toolbar">${toolbarLeft(bar, chips(ctx))}<div class="sorts"><span>${esc(t('sort.label'))}</span><div class="seg" id="songsort">${
    inOrder(sorts).map((x) => sortBtn('data-sort', x, col, dir)).join('')}</div></div></div>`;
  if (!list.length) {
    el.innerHTML = hero + `<div class="empty">${icon('search')}<p>${esc(t('empty.noMatch'))}<br>${esc(t('empty.noMatchHint'))}</p></div>`;
    return { list, vlist: null, refresh() {} };
  }
  el.innerHTML = hero + '<div class="songs" id="songlist"></div>';
  const vlist = mountVList(el.querySelector('#songlist'), {
    count: list.length,
    rowH: rowHeight(),
    render: (i) => rowHtml(ctx, list[i], q),
  });
  return { list, vlist, refresh: () => vlist.update({ rowH: rowHeight() }) };
}
