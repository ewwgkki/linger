// Linger on a phone: four tabs (home, library, playlists, search), each with its own page stack;
// a mini player above the tabs and a full-screen player page. Shares the backend and the pure
// modules (library data, playlists, lyrics, i18n) with the desktop interface.
import { api, isMock } from '../api.js';
import { t, initI18n, applyI18n, setLanguage, onLanguage, lang, LANGS, LANG_NAMES, detectLang } from '../i18n.js';
import { esc, mmss, playable, fmtLabel, quality } from '../util.js';
import { libraryIds, songIndex, spareCount, dupGroups } from '../dups.js';
import { initPlatform, isAndroid } from '../platform.js';
import { recapModel, windows } from '../views/recap.js';
import { pl, FAV, initPlaylists, loadItems, itemsToRows, createPlaylist, renamePlaylist, deletePlaylist, errKey } from '../playlists.js';
import { initLyrics, ly, setNetease } from '../lyrics.js';
import { $, icon, cover, groupCover, tint, toast, openSheet, closeSheet, sheetOpen, initSheet, item, promptName, confirmSheet, onLongPress } from './ui.js';
import { initPlayer, playAll, playerState, onPlayer, playSongs, queueSongs, toggle, setFav, isFav, openNowPlaying, closeNowPlaying, nowPlayingOpen, refreshPlayer, paintFav, songMenuForNow, systemBars } from './player.js';
import { letterOf, matches } from './search.js';
import { reportReady } from '../uiupdate.js';
import { initPhoneUpdate, updateRow, bindUpdateRow } from './update.js';
import { libraryChange } from './libchange.js';
import { openLyricFinder, openCoverFinder } from './finder.js';

const ctx = { lib: { songs: [], roots: [], hidden: [] }, byId: new Map(), caps: {} };
const collator = new Intl.Collator('zh-Hans-CN-u-co-pinyin', { numeric: true, sensitivity: 'base' });
const store = {
  get: (k, d) => { try { const v = localStorage.getItem('linger.m.' + k); return v == null ? d : JSON.parse(v); } catch (_) { return d; } },
  set: (k, v) => { try { localStorage.setItem('linger.m.' + k, JSON.stringify(v)); } catch (_) { /* ignore */ } },
};
const state = { libTab: store.get('libTab', 'songs'), sort: store.get('sort', 'title'), q: '' };
const artistOf = (s) => s.a || t('m.unknownArtist');
const minutes = (songs) => Math.round(songs.reduce((a, s) => a + (s.s || 0), 0) / 60);
const songsMeta = (songs) => `${t('meta.songs', { n: songs.length })} · ${t('m.minutes', { n: minutes(songs) })}`;

/** Name order: by A-Z letter first (Chinese by pinyin initial), so the index bar groups line up. */
function byName(get) {
  const key = new Map();
  const k = (x) => { let v = key.get(x); if (!v) { v = letterOf(get(x)); key.set(x, v); } return v; };
  return (a, b) => {
    const la = k(a), lb = k(b);
    if (la !== lb) return la === '#' ? 1 : lb === '#' ? -1 : la < lb ? -1 : 1;
    return collator.compare(get(a) || '', get(b) || '');
  };
}

// ---------- groups ----------
let groupsCache = null;
function groups() {
  if (groupsCache) return groupsCache;
  const albums = new Map(), artists = new Map();
  for (const s of ctx.lib.songs) {
    if (s.b) {
      const k = s.b + '\u0000' + (s.a || '');
      if (!albums.has(k)) albums.set(k, { name: s.b, artist: s.a || '', songs: [] });
      albums.get(k).songs.push(s);
    }
    const a = s.a || '';
    if (!artists.has(a)) artists.set(a, { name: a, songs: [] });
    artists.get(a).songs.push(s);
  }
  const trackOrder = (x, y) => (x.n || 999) - (y.n || 999) || collator.compare(x.t, y.t);
  for (const g of albums.values()) g.songs.sort(trackOrder);
  groupsCache = {
    albums: [...albums.values()].sort(byName((g) => g.name)),
    artists: [...artists.values()].sort(byName((g) => g.name || '￿')),
  };
  return groupsCache;
}

function sortedSongs() {
  const list = [...ctx.lib.songs];
  if (state.sort === 'added') return list.sort((a, b) => (b.ad || 0) - (a.ad || 0));
  if (state.sort === 'artist') return list.sort(byName((s) => s.a || '￿'));
  return list.sort(byName((s) => s.t));
}

// ---------- rows ----------
/** Song rows; `opts.num` shows track numbers, `opts.sub(s)` the second line. */
function songRows(list, opts = {}) {
  const now = playerState().id;
  return list.map((s, i) => {
    const sub = opts.sub ? opts.sub(s) : [artistOf(s), s.b].filter(Boolean).join(' · ');
    const lead = opts.num ? `<span class="num">${s.id === now ? icon('play') : s.n || i + 1}</span>` : cover(s);
    const off = s.missing || !playable(s, ctx.caps);
    return `<div class="row${s.id === now ? ' on' : ''}${off ? ' off' : ''}" data-i="${i}" data-id="${esc(s.id)}" role="button">${lead}<span class="t"><b>${esc(s.t)}</b><span>${esc(sub)}</span></span><button type="button" class="more" data-more="${i}">${icon('vmore')}</button></div>`;
  }).join('');
}

/** Wires a list of song rows in `el`: tap plays from there, ⋮ or long press opens the song menu. */
function bindSongs(el, list, opts = {}) {
  el.onclick = (e) => {
    const more = e.target.closest('[data-more]');
    if (more) { songMenu(list[+more.dataset.more], opts); return; }
    const row = e.target.closest('.row[data-i]');
    if (row) playSongs(list, +row.dataset.i);
  };
  onLongPress(el, '.row[data-i]', (row) => songMenu(list[+row.dataset.i], opts));
}

// ---------- song menu ----------
function songMenu(s, opts = {}) {
  if (!s) return;
  const fav = isFav(s.id);
  const items = [
    !opts.fromPlayer && item('next', 'nextup', t('menu.playNext')),
    !opts.fromPlayer && item('queue', 'queue', t('menu.addQueue')),
    item('fav', fav ? 'heartf' : 'heart', t(fav ? 'm.unfav' : 'm.fav'), fav ? 'on' : ''),
    item('save', 'plus', t('m.addToPlaylist')),
    s.a && item('artist', 'mic', t('menu.viewArtist')),
    s.b && item('album', 'disc', t('menu.viewAlbum')),
    item('info', 'info', t('menu.details')),
    // lyrics belong to the playing song: only from the now-playing page
    opts.fromPlayer && ly.id === s.id && item('lyr', 'lyr', t('m.findLyrics')),
    !s.missing && item('cover', 'image', t('cover.search')),
    opts.playlist != null && item('remove', 'trash', t(opts.playlist === FAV ? 'menu.removeFromFav' : 'menu.removeFromPl'), 'danger'),
    // library lists and the now-playing page (not playlists): takes the song out of Linger, the file stays
    opts.playlist == null && !s.missing && item('hide', 'eyeoff', t('menu.hide')),
  ].filter(Boolean).join('');
  openSheet(`<div class="sh-head">${cover(s)}<span class="t"><b>${esc(s.t)}</b><span>${esc([artistOf(s), s.b].filter(Boolean).join(' · '))}</span></span></div>${items}`, (act) => {
    if (act === 'next' || act === 'queue') queueSongs([s.id], act === 'next');
    else if (act === 'fav') setFav([s.id], !fav);
    else if (act === 'save') setTimeout(() => saveTo([s.id]), 0);
    else if (act === 'artist') { closeNowPlaying(); openGroup('artist', s.a); }
    else if (act === 'album') { closeNowPlaying(); openGroup('album', s.b, s.a); }
    else if (act === 'info') setTimeout(() => songInfo(s), 0);
    else if (act === 'lyr') setTimeout(() => openLyricFinder(s), 0);
    else if (act === 'cover') setTimeout(() => openCoverFinder(s, ctx.lib.songs, loadLibrary), 0);
    else if (act === 'hide') setTimeout(() => hideSongs([s.id]), 0);
    else if (act === 'remove') {
      if (opts.playlist === FAV) setFav([s.id], false);
      else api.invoke('playlist_remove', { id: opts.playlist, itemIds: [s._i] }).catch((e) => toast(t(errKey(e))));
    }
  });
}

/** Hides songs from the library after a confirm; the files are left alone. */
async function hideSongs(ids) {
  if (!(await confirmSheet(t('hide.confirmTitle'), t('hide.confirmText'), t('menu.hide')))) return;
  try {
    await api.invoke('set_songs_hidden', { songIds: ids, hide: true });
    await loadLibrary();
    toast(t('hide.done', { n: ids.length }), 4500);
  } catch (e) { toast(String(e)); }
}

function saveTo(ids) {
  const rows = pl.list.map((p) => `<button type="button" class="sh-item" data-act="${p.id}">${icon('pl')}<span>${esc(p.name)}</span><span class="r">${esc(t('meta.songs', { n: p.count || 0 }))}</span></button>`).join('');
  openSheet(`<div class="sh-title">${esc(t('m.addToPlaylist'))}</div>${item('new', 'plus', t('playlist.newTitle'))}${rows}`, (act) => {
    if (act === 'new') {
      setTimeout(async () => {
        const name = await promptName(t('playlist.newTitle'));
        if (!name) return;
        try { await createPlaylist(name, ids); toast(t('m.addedTo', { name })); } catch (e) { toast(t(errKey(e))); }
      }, 0);
      return;
    }
    const p = pl.list.find((x) => x.id === +act);
    api.invoke('save_songs', { songIds: ids, add: [+act], remove: [] })
      .then((r) => toast(r && r.added ? t('m.addedTo', { name: p ? p.name : '' }) : t('m.alreadyIn')))
      .catch((e) => toast(t(errKey(e))));
  });
}

function songInfo(s) {
  const root = ctx.lib.roots.find((r) => r.id === s.r);
  const path = root ? root.path.replace(/[\\/]+$/, '') + '/' + (s.p || '') : s.p || '';
  const kv = [
    [t('sort.title'), s.t], [t('sort.artist'), s.a], [t('sort.album'), s.b], [t('sort.duration'), s.s ? mmss(s.s) : ''],
    [t('m.format'), [s.c && s.c.toUpperCase(), s.br ? `${s.br} kbps` : ''].filter(Boolean).join(' · ')], [t('m.file'), path],
  ].filter(([, v]) => v);
  openSheet(`<div class="sh-head">${cover(s)}<span class="t"><b>${esc(s.t)}</b><span>${esc(artistOf(s))}</span></span></div>
    <dl class="kv">${kv.map(([k, v]) => `<dt>${esc(k)}</dt><dd>${esc(v)}</dd>`).join('')}</dl>`, () => {});
}

// ---------- navigation ----------
const TABS = ['home', 'lib', 'pl', 'search'];
const stacks = { home: [], lib: [], pl: [], search: [] };
let tab = 'home';

/** A page: `render(el)` fills it; it runs again when the library or playlists change. */
function makePage(render, key) {
  const el = document.createElement('section');
  el.className = 'page';
  const page = { el, render, key };
  page.paint = () => { const top = el.scrollTop; render(el, page); el.scrollTop = top; };
  render(el, page);
  return page;
}

function showTab(name) {
  tab = name;
  for (const k of TABS) stacks[k].forEach((p, i) => { p.el.hidden = k !== name || i !== stacks[k].length - 1; });
  for (const b of $('nav').children) b.classList.toggle('on', b.dataset.tab === name);
  if (name === 'search') setTimeout(() => { const i = document.getElementById('q'); if (i && !state.q && stacks.search.length === 1) i.focus(); }, 80);
}

function push(name, render, key) {
  closeSheet();
  if (tab !== name) showTab(name);
  const st = stacks[name];
  const prev = st[st.length - 1];
  const page = makePage(render, key);
  page.el.classList.add('in');
  $('stage').append(page.el);
  st.push(page);
  requestAnimationFrame(() => requestAnimationFrame(() => {
    page.el.classList.remove('in');
    if (prev) { prev.el.classList.add('under'); setTimeout(() => { if (st[st.length - 1] !== prev) prev.el.hidden = true; prev.el.classList.remove('under'); }, 280); }
  }));
  return page;
}

function pop() {
  const st = stacks[tab];
  if (st.length < 2) return false;
  const page = st.pop();
  const prev = st[st.length - 1];
  prev.el.hidden = false;
  page.el.classList.add('in');
  setTimeout(() => page.el.remove(), 280);
  return true;
}

function popToRoot(name) {
  const st = stacks[name];
  while (st.length > 1) st.pop().el.remove();
  st[0].el.hidden = name !== tab;
  st[0].el.scrollTo({ top: 0, behavior: 'smooth' });
}

function repaintAll() {
  groupsCache = null;
  for (const k of TABS) for (const p of stacks[k]) p.paint();
}

/** Android back button: closes the top layer; false at the home page's root (Android then backgrounds Linger). */
function back() {
  if (sheetOpen()) { closeSheet(); return true; }
  if (nowPlayingOpen()) { closeNowPlaying(); return true; }
  if (pop()) return true;
  if (tab !== 'home') { showTab('home'); return true; }
  return false;
}

// ---------- home ----------
let topSongs = null;
function loadTop() {
  const now = new Date();
  api.invoke('recap_stats', { recentSince: Math.floor(now / 1000) - 90 * 86400, yearSince: Math.floor(new Date(now.getFullYear(), 0, 1) / 1000) })
    .then((r) => { topSongs = (r && r.songs) || []; stacks.home[0] && stacks.home[0].paint(); })
    .catch((e) => console.error('recap_stats', e));
}

function cardRow(songs, act) {
  return `<div class="hrow">${songs.map((s, i) => `<button type="button" class="card" data-${act}="${i}">${cover(s)}<b>${esc(s.t)}</b><span>${esc(artistOf(s))}</span></button>`).join('')}</div>`;
}

const THEMES = ['paper', 'record', 'fresh', 'wine', 'shan'];
const theme = () => document.documentElement.dataset.mtheme || 'paper';
/** Switches the phone theme (one of THEMES); it is kept for the next start too. */
function setTheme(name) {
  document.documentElement.dataset.mtheme = name;
  store.set('theme', name);
  repaintAll();
  systemBars();
}
/** The sidebar record of the desktop app, as the paper theme's home logo. */
const LOGO = '<svg class="logo" viewBox="0 0 36 36" aria-hidden="true"><circle cx="18" cy="18" r="16.6" fill="#26272c"/><path d="M7.6 14.2A11 11 0 0 1 14.2 7.6" fill="none" stroke="#fbf3e6" stroke-opacity=".45" stroke-width="1.8" stroke-linecap="round"/><circle cx="18" cy="18" r="6.6" fill="var(--accent)"/><circle cx="18" cy="18" r="1.7" fill="#26272c"/></svg>';
const greeting = () => { const h = new Date().getHours(); return t(h < 11 ? 'm.greet.morning' : h < 18 ? 'm.greet.afternoon' : 'm.greet.evening'); };

function renderHome(el) {
  const songs = ctx.lib.songs;
  const ps = playerState();
  const cur = ps.id && ctx.byId.get(ps.id);
  const g = groups();
  const th = theme();
  const recent = [...songs].sort((a, b) => (b.ad || 0) - (a.ad || 0)).slice(0, 12);
  const top = (topSongs || []).map((x) => ctx.byId.get(x.id)).filter(Boolean).slice(0, 12);
  // a repaint (a song started, a cover arrived) must not scroll the card rows back to the start
  const rowScroll = [...el.querySelectorAll('.hrow')].map((r) => r.scrollLeft);
  const gear = `<button type="button" class="ib gear" id="opensettings">${icon('gear')}</button>`;
  const shelves = `${recent.length ? `<div class="sec"><h2>${esc(t('m.recentlyAdded'))}</h2><button type="button" data-go="added">${esc(t('m.all'))}${icon('chev')}</button></div>${cardRow(recent, 'recent')}` : ''}
    ${songs.length ? `<div class="sec"><h2>${esc(t('m.mostPlayed'))}</h2><button type="button" data-go="recap">${esc(t('recap.title'))}${icon('chev')}</button></div>${top.length ? cardRow(top, 'top') : `<p class="sec-hint">${esc(t('m.recap.none'))}</p>`}` : ''}`;
  // no music folder at all (the first-launch question was skipped): offer it again
  const pickBtn = !scanning && isAndroid && !ctx.lib.roots.length ? `<div class="btns"><button type="button" class="btn pri" id="pickscope">${esc(t('m.scope.button'))}</button></div>` : '';
  const empty = songs.length ? '' : `<div class="hero empty">${esc(t(scanning ? 'm.scanning' : 'm.noSongs'))}${scanning ? `<br><small id="scanprog">${esc(scanText)}</small>` : ''}${pickBtn}</div>`;
  const go = (k, ic, label, n) => `<button type="button" data-go="${k}">${icon(ic)}<span>${esc(label)}</span><small>${n}</small></button>`;
  const links = [go('songs', 'lib', t('nav.songs'), songs.length), go('albums', 'disc', t('nav.albums'), g.albums.length),
    go('artists', 'mic', t('nav.artists'), g.artists.length), go('fav', 'heart', t('m.favShort'), pl.favItems.length)];
  if (th === 'paper' || th === 'wine') {
    el.innerHTML = `<div class="hdr brand">${LOGO}<div class="brand-t"><b>Linger</b><small>${esc(songsMeta(songs))}</small></div>${gear}</div>
      <button type="button" class="sfield" data-go="search">${icon('search')}<span>${esc(t('m.searchAll'))}</span></button>
      ${empty || `<div class="group links">${go('playall', 'play', t('m.playAll'), '')}${links.join('')}</div>`}${shelves}`;
  } else if (th === 'shan') {
    el.innerHTML = `<div class="hdr brand">${LOGO}<div class="brand-t"><b>${esc(t('app.name'))}</b></div>${gear}</div>
      ${empty || `<div class="shero"><small>${esc(t('m.myLibrary'))}</small><b>${esc(t('meta.songs', { n: songs.length }))}</b><span>${esc(t('m.minutes', { n: minutes(songs) }))}</span>
        <button type="button" class="btn pri" data-go="playall">${icon('play')}${esc(t('m.playAll'))}</button></div>
      <div class="stiles">${links.join('')}</div>`}${shelves}`;
  } else if (th === 'record') {
    el.innerHTML = `<div class="hdr"><h1>Linger</h1>${gear}</div>
      ${empty || `<div class="rhero"><small>${esc(t('m.myLibrary'))}</small><b>${esc(t('meta.songs', { n: songs.length }))}</b><span>${esc(t('m.minutes', { n: minutes(songs) }))}</span>
        <i class="rhero-disc${ps.playing ? ' on' : ''}"><i class="${cur ? tint(cur.b || cur.t) : 'g6'}">${cur ? cover(cur).replace(/^<span[^>]*>|<\/span>$/g, '') : ''}</i></i>
        <button type="button" class="rhero-go" data-go="playall">${icon('play')}${esc(t('m.playAll'))}</button></div>
      <div class="tiles">${links.join('')}</div>`}${shelves}`;
  } else {
    el.innerHTML = `<div class="hdr"><small class="greet">${esc(greeting())}</small><span class="sp"></span>${gear}</div>
      <h1 class="ask">${esc(t('m.ask1'))}<br><em>${esc(t('m.ask2'))}</em></h1>
      ${cur ? `<button type="button" class="cont" id="hero">${cover(cur)}<span class="t"><small>${esc(t(ps.playing ? 'm.nowPlaying' : 'm.continue'))}</small><b>${esc(cur.t)}</b><span>${esc(artistOf(cur))}</span></span><span class="pb" id="heropp">${icon(ps.playing ? 'pause' : 'play')}</span></button>` : ''}
      ${empty || `<div class="quick">${go('playall', 'play', t('m.playAll'), songs.length)}${links[3]}${links[2]}${links[1]}</div>`}${shelves}`;
  }
  el.querySelectorAll('.hrow').forEach((r, i) => { if (rowScroll[i]) r.scrollLeft = rowScroll[i]; });
  el.onclick = (e) => {
    const b = e.target.closest('button');
    if (!b) return;
    if (b.id === 'opensettings') push('home', renderSettings);
    else if (b.id === 'pickscope') askScope();
    else if (b.id === 'heropp' || e.target.closest('#heropp')) toggle();
    else if (b.id === 'hero') openNowPlaying();
    else if (b.dataset.go === 'playall') playAll(songs);
    else if (b.dataset.go === 'search') { showTab('search'); popToRoot('search'); }
    else if (b.dataset.go === 'recap') openRecap();
    else if (b.dataset.go === 'fav') { showTab('pl'); popToRoot('pl'); openPlaylist(FAV); }
    else if (b.dataset.go) {
      if (b.dataset.go === 'added') { state.sort = 'added'; store.set('sort', 'added'); }
      state.libTab = b.dataset.go === 'added' ? 'songs' : b.dataset.go;
      store.set('libTab', state.libTab);
      popToRoot('lib');
      stacks.lib[0].paint();
      showTab('lib');
    } else if (b.dataset.recent != null) playSongs(recent, +b.dataset.recent);
    else if (b.dataset.top != null) playSongs(top, +b.dataset.top);
  };
  // long press on a card: the song menu (bound once; the lists change with every paint)
  el.longCard = (c) => songMenu(c.dataset.recent != null ? recent[+c.dataset.recent] : top[+c.dataset.top]);
  if (!el.dataset.lp) { el.dataset.lp = '1'; onLongPress(el, '.card', (c) => el.longCard(c)); }
}

// ---------- listening recap ----------
let recapStats = null;
let recapKind = 'songs';
/** Year totals, then the last 30 days by songs, artists or albums. Same numbers as the desktop page. */
function renderRecap(el) {
  const head = `<div class="hdr"><button type="button" class="ib back" id="back">${icon('back')}</button></div>
    <div class="rcp-head"><h1>${esc(t('recap.title'))}</h1><p>${esc(t('m.recap.local'))}</p></div>`;
  const m = recapModel(recapStats);
  let body = '';
  if (recapStats && m.empty) body = `<div class="empty">${icon('note')}<p>${esc(t('recap.empty'))}</p></div>`;
  else if (recapStats) {
    const g = groups();
    const top = m.yearTop && ctx.byId.get(m.yearTop.id);
    const year = `<div class="rcp-year"><small>${esc(t('recap.year', { year: new Date().getFullYear() }))}</small>
      <div class="rcp-nums"><span><b>${m.yearPlays.toLocaleString(lang())}</b>${esc(t('recap.yearPlays', { n: m.yearPlays }))}</span><span><b>${esc(m.yearTime)}</b>${esc(t('recap.yearTime'))}</span></div>
      ${m.yearTop ? `<button type="button" class="rcp-top" data-rp="${esc(m.yearTop.id)}">${top ? cover(top) : `<span class="cv ${tint(m.yearTop.title)}">${icon('note')}</span>`}<span class="t"><small>${esc(t('recap.yearTop'))}</small><b>${esc(m.yearTop.title)}</b><span>${esc(m.yearTop.artist || '')}</span></span></button>` : ''}</div>`;
    const tabs = ['songs', 'artists', 'albums'].map((k) => `<button type="button" data-rk="${k}" class="${recapKind === k ? 'on' : ''}">${esc(t('recap.' + k))}</button>`).join('');
    const rows = recapKind === 'songs'
      ? m.songs.map((x) => { const s = ctx.byId.get(x.id); return { name: x.title, sub: x.artist, plays: x.plays, cv: s ? cover(s) : `<span class="cv ${tint(x.title)}">${icon('note')}</span>`, attr: `data-rp="${esc(x.id)}"` }; })
      : recapKind === 'artists'
        ? m.artists.map((x) => { const a = g.artists.find((y) => y.name === x.name); return { name: x.name, sub: '', plays: x.plays, cv: groupCover(a ? a.songs : [], x.name, 'round'), attr: `data-rar="${esc(x.name)}"` }; })
        : m.albums.map((x) => { const a = g.albums.find((y) => y.name === x.name && y.artist === x.artist) || g.albums.find((y) => y.name === x.name); return { name: x.name, sub: x.artist, plays: x.plays, cv: groupCover(a ? a.songs : [], x.name), attr: `data-ral="${esc(x.name)}" data-raa="${esc(x.artist)}"` }; });
    const list = rows.length ? `<div class="rcp-list">${rows.map((r, i) => `<button type="button" class="rcp-row${i ? '' : ' lead'}" ${r.attr}><span class="n">${i + 1}</span>${r.cv}<span class="t"><b>${esc(r.name)}</b>${r.sub ? `<span>${esc(r.sub)}</span>` : ''}</span><span class="c">${esc(t('recap.plays', { n: r.plays }))}</span></button>`).join('')}</div>`
      : `<p class="sec-hint">${esc(t('recap.nothingRecent'))}</p>`;
    body = `${year}<div class="sec"><h2>${esc(t('recap.recent'))}</h2></div><div class="tabs rcp-tabs">${tabs}</div>${list}`;
  }
  el.innerHTML = head + body;
  el.onclick = (e) => {
    const b = e.target.closest('button');
    if (!b) return;
    if (b.id === 'back') pop();
    else if (b.dataset.rk) { recapKind = b.dataset.rk; renderRecap(el); }
    else if (b.dataset.rp) { const s = ctx.byId.get(b.dataset.rp); if (s) playSongs([s], 0); else toast(t('m.gone')); }
    else if (b.dataset.rar != null) openGroup('artist', b.dataset.rar);
    else if (b.dataset.ral != null) openGroup('album', b.dataset.ral, b.dataset.raa);
  };
}
function openRecap() {
  const page = push('home', renderRecap);
  const { recent, year } = windows();
  api.invoke('recap_stats', { recentSince: recent, yearSince: year })
    .then((r) => { recapStats = r; if (page.el.isConnected) page.paint(); })
    .catch((e) => console.error('recap_stats', e));
}

// ---------- library ----------
const SORTS = ['title', 'artist', 'added'];
function renderLibrary(el) {
  const tabs = ['songs', 'albums', 'artists'].map((k) => `<button type="button" data-lt="${k}" class="${state.libTab === k ? 'on' : ''}">${esc(t('nav.' + k))}</button>`).join('');
  let body = '', az = '';
  const g = groups();
  if (!ctx.lib.songs.length) body = `<div class="empty">${icon('lib')}<h3>${esc(t('m.noSongs'))}</h3></div>`;
  else if (state.libTab === 'songs') {
    const list = sortedSongs();
    el._list = list;
    body = `<div class="bar"><button type="button" class="shuffle" id="shuffleall">${icon('shuf')}${esc(t('m.shuffleAll'))}</button>
      <button type="button" class="sortbtn" id="sortbtn">${esc(t('m.sort.' + state.sort))}${icon('down')}</button></div><div class="rows" id="librows">${songRows(list)}</div>`;
    if (state.sort !== 'added') az = indexBar(list.map((s) => letterOf(state.sort === 'artist' ? s.a || '#' : s.t)));
  } else if (state.libTab === 'albums') {
    body = `<div class="plgrid" id="libgrid">${g.albums.map((a, i) => `<button type="button" class="card" data-al="${i}" data-l="${letterOf(a.name)}">${groupCover(a.songs, a.name)}<b>${esc(a.name)}</b><span>${esc(a.artist || t('m.unknownArtist'))}</span></button>`).join('')}</div>`;
    az = indexBar(g.albums.map((a) => letterOf(a.name)));
  } else {
    body = `<div class="rows" id="librows">${g.artists.map((a, i) => `<button type="button" class="row round" data-ar="${i}">${groupCover(a.songs, a.name)}<span class="t"><b>${esc(a.name || t('m.unknownArtist'))}</b><span>${esc(t('meta.songs', { n: a.songs.length }))}</span></span></button>`).join('')}</div>`;
    az = indexBar(g.artists.map((a) => letterOf(a.name || '#')));
  }
  el.innerHTML = `<div class="hdr"><h1>${esc(t('m.tab.library'))}</h1></div><div class="tabs">${tabs}</div>${body}${az}`;
  el.onclick = (e) => {
    const b = e.target.closest('button,[data-i]');
    if (!b) return;
    if (b.dataset.lt) { state.libTab = b.dataset.lt; store.set('libTab', b.dataset.lt); el.scrollTop = 0; renderLibrary(el); }
    else if (b.id === 'shuffleall') showRow(el, playSongs(el._list, 0, true));
    else if (b.id === 'sortbtn') sortSheet(el);
    else if (b.dataset.al != null) { const a = g.albums[+b.dataset.al]; openGroup('album', a.name, a.artist); }
    else if (b.dataset.ar != null) openGroup('artist', g.artists[+b.dataset.ar].name);
  };
  const rows = el.querySelector('#librows');
  if (rows && state.libTab === 'songs') bindSongs(rows, el._list);
  bindIndex(el);
}

/** Scrolls page `el` so the row of song `id` is in the middle, and flashes it (after shuffle all). */
function showRow(el, id) {
  const row = id && [...el.querySelectorAll('.row[data-id]')].find((r) => r.dataset.id === id);
  if (!row) return;
  // rows off screen only have an estimated height (content-visibility), so the spot can move once
  // the rows on the way are laid out: jump, then correct for a few frames until it holds
  let n = 0;
  const centre = () => {
    const off = row.getBoundingClientRect().top - el.getBoundingClientRect().top - (el.clientHeight - row.offsetHeight) / 2;
    if (Math.abs(off) > 2) el.scrollTop += off;
    if (++n < 30) requestAnimationFrame(centre);
  };
  centre();
  row.classList.remove('flash');
  void row.offsetWidth;
  row.classList.add('flash');
  row.addEventListener('animationend', () => row.classList.remove('flash'), { once: true });
}

function sortSheet(el) {
  openSheet(`<div class="sh-title">${esc(t('sort.label'))}</div>${SORTS.map((k) => item(k, k === state.sort ? 'check' : 'sort', t('m.sort.' + k), k === state.sort ? 'on' : '')).join('')}`, (act) => {
    state.sort = act; store.set('sort', act); el.scrollTop = 0; renderLibrary(el);
  });
}

/** A-Z bar for a list whose items carry letters `letters` (in list order). */
function indexBar(letters) {
  const present = [...new Set(letters)];
  if (present.length < 4) return '';
  return `<div class="az" data-letters="${esc(JSON.stringify(letters))}">${present.map((l) => `<span>${l}</span>`).join('')}</div>`;
}

function bindIndex(el) {
  const bar = el.querySelector('.az');
  if (!bar) return;
  const letters = JSON.parse(bar.dataset.letters);
  const items = () => [...el.querySelectorAll('#librows > [data-i], #librows > [data-ar], #libgrid > [data-al]')];
  let pop = null;
  const jump = (y) => {
    const spans = [...bar.children];
    const r = bar.getBoundingClientRect();
    const k = Math.max(0, Math.min(spans.length - 1, Math.floor(((y - r.top) / r.height) * spans.length)));
    const letter = spans[k].textContent;
    const at = letters.indexOf(letter);
    const target = items()[at];
    if (target) el.scrollTop = target.offsetTop - 110;
    if (!pop) { pop = document.createElement('div'); pop.className = 'az-pop'; document.body.append(pop); }
    pop.textContent = letter;
  };
  const end = () => { if (pop) { pop.remove(); pop = null; } };
  bar.addEventListener('pointerdown', (e) => { bar.setPointerCapture(e.pointerId); jump(e.clientY); });
  bar.addEventListener('pointermove', (e) => { if (e.buttons || e.pointerType === 'touch') jump(e.clientY); });
  bar.addEventListener('pointerup', end);
  bar.addEventListener('pointercancel', end);
}

/** Album or artist page, in the library tab. */
function openGroup(kind, name, artist) {
  const target = tab === 'search' || tab === 'home' ? tab : 'lib';
  push(target, (el) => {
    const g = groups();
    const grp = kind === 'album'
      ? g.albums.find((a) => a.name === name && (artist == null || a.artist === (artist || ''))) || g.albums.find((a) => a.name === name)
      : g.artists.find((a) => a.name === (name || ''));
    if (!grp) { el.innerHTML = `<div class="hdr"><button type="button" class="ib back" id="back">${icon('back')}</button></div><div class="empty">${esc(t('m.gone'))}</div>`; el.querySelector('#back').onclick = pop; return; }
    let list = grp.songs;
    let extra = '';
    if (kind === 'artist') {
      list = [...grp.songs].sort((a, b) => collator.compare(a.b || '￿', b.b || '￿') || (a.n || 999) - (b.n || 999));
      const albums = g.albums.filter((a) => a.artist === grp.name);
      if (albums.length > 1) extra = `<div class="sec"><h2>${esc(t('nav.albums'))}</h2></div><div class="hrow">${albums.map((a, i) => `<button type="button" class="card" data-al="${i}">${groupCover(a.songs, a.name)}<b>${esc(a.name)}</b><span>${esc(t('meta.songs', { n: a.songs.length }))}</span></button>`).join('')}</div><div class="sec"><h2>${esc(t('nav.songs'))}</h2></div>`;
      el._albums = albums;
    }
    const sub = kind === 'album' ? `${artistOf(grp.songs[0])} · ${songsMeta(list)}` : songsMeta(list);
    el.innerHTML = `<div class="hdr"><button type="button" class="ib back" id="back">${icon('back')}</button></div>
      <div class="det">${groupCover(list, grp.name, kind === 'artist' ? 'round' : '')}<h2>${esc(grp.name || t('m.unknownArtist'))}</h2><p>${esc(sub)}</p></div>
      <div class="btns"><button type="button" class="btn pri" id="playall">${icon('play')}${esc(t('hero.play'))}</button><button type="button" class="btn" id="shufall">${icon('shuf')}${esc(t('hero.shuffle'))}</button></div>
      ${extra}<div class="rows" id="grows">${songRows(list, kind === 'album' ? { num: true, sub: (s) => mmss(s.s || 0) } : { sub: (s) => s.b || '' })}</div>`;
    el.querySelector('#back').onclick = pop;
    el.querySelector('#playall').onclick = () => playSongs(list, 0);
    el.querySelector('#shufall').onclick = () => showRow(el, playSongs(list, 0, true));
    el.querySelectorAll('[data-al]').forEach((b) => { b.onclick = () => { const a = el._albums[+b.dataset.al]; openGroup('album', a.name, a.artist); }; });
    bindSongs(el.querySelector('#grows'), list);
  });
}

// ---------- playlists ----------
function renderPlaylists(el) {
  const favRows = itemsToRows(pl.favItems, ctx.byId);
  const mosaic = (p) => {
    const rows = itemsToRows(cachedOrEmpty(p.id), ctx.byId).filter((s) => s.pc).slice(0, 4);
    if (rows.length < 4) return rows.length ? cover(rows[0]) : `<span class="cv ${tint(p.name)}">${icon('pl')}</span>`;
    return `<span class="cv mosaic">${rows.map((s) => cover(s).replace(/^<span class="cv[^"]*"/, '<span')).join('')}</span>`;
  };
  el.innerHTML = `<div class="hdr"><h1>${esc(t('m.tab.playlists'))}</h1><button type="button" class="ib" id="newpl">${icon('plus')}</button></div>
    <div class="plgrid">
      <button type="button" class="card" data-pl="${FAV}"><span class="cv fav-cv">${icon('heart')}</span><b>${esc(t('fav.title'))}</b><span>${esc(t('meta.songs', { n: favRows.length }))}</span></button>
      ${pl.list.map((p) => `<button type="button" class="card" data-pl="${p.id}">${mosaic(p)}<b>${esc(p.name)}</b><span>${esc(t('meta.songs', { n: p.count || 0 }))}</span></button>`).join('')}
      <button type="button" class="card" id="newpl2"><span class="cv new-cv">${icon('plus')}</span><b>${esc(t('playlist.newTitle'))}</b></button>
    </div>`;
  el.onclick = async (e) => {
    const b = e.target.closest('button');
    if (!b) return;
    if (b.id === 'newpl' || b.id === 'newpl2') {
      const name = await promptName(t('playlist.newTitle'));
      if (name) createPlaylist(name).then((p) => openPlaylist(p.id)).catch((err) => toast(t(errKey(err))));
    } else if (b.dataset.pl != null) openPlaylist(+b.dataset.pl);
  };
  for (const p of pl.list) if (!cached.has(p.id)) loadItems(p.id).then((items) => { cached.set(p.id, items); if (stacks.pl[0]) stacks.pl[0].paint(); }).catch(() => {});
}
const cached = new Map();
const cachedOrEmpty = (id) => cached.get(id) || [];

function openPlaylist(id) {
  push('pl', (el) => {
    const p = id === FAV ? { id: FAV, name: t('fav.title') } : pl.list.find((x) => x.id === id);
    if (!p) { pop(); return; }
    const paint = (items) => {
      const list = itemsToRows(items, ctx.byId);
      const head = id === FAV ? `<span class="cv fav-cv">${icon('heart')}</span>` : groupCover(list, p.name);
      el.innerHTML = `<div class="hdr"><button type="button" class="ib back" id="back">${icon('back')}</button><span class="sp"></span>${id === FAV ? '' : `<button type="button" class="ib" id="plmore">${icon('vmore')}</button>`}</div>
        <div class="det">${head}<h2>${esc(p.name)}</h2><p>${esc(songsMeta(list))}</p></div>
        ${list.length ? `<div class="btns"><button type="button" class="btn pri" id="playall">${icon('play')}${esc(t('hero.play'))}</button><button type="button" class="btn" id="shufall">${icon('shuf')}${esc(t('hero.shuffle'))}</button></div>
        <div class="rows" id="plrows">${songRows(list)}</div>` : `<div class="empty"><p>${esc(t('m.emptyPlaylist'))}</p></div>`}`;
      el.querySelector('#back').onclick = pop;
      if (list.length) {
        el.querySelector('#playall').onclick = () => playSongs(list, 0);
        el.querySelector('#shufall').onclick = () => showRow(el, playSongs(list, 0, true));
        bindSongs(el.querySelector('#plrows'), list, { playlist: id });
      }
      const more = el.querySelector('#plmore');
      if (more) more.onclick = () => playlistMenu(p);
    };
    paint(id === FAV ? pl.favItems : cachedOrEmpty(id));
    if (id !== FAV) loadItems(id).then((items) => { cached.set(id, items); paint(items); }).catch((e) => console.error('get_playlist', e));
  }, 'pl:' + id);
}

function playlistMenu(p) {
  openSheet(`<div class="sh-title">${esc(p.name)}</div>${item('rename', 'edit', t('playlist.rename'))}${item('delete', 'trash', t('playlist.delete'), 'danger')}`, (act) => {
    setTimeout(async () => {
      if (act === 'rename') {
        const name = await promptName(t('playlist.renameTitle'), p.name);
        if (name && name !== p.name) renamePlaylist(p.id, name).catch((e) => toast(t(errKey(e))));
      } else if (await confirmSheet(t('playlist.deleteTitle'), t('playlist.deleteText', { name: p.name }), t('playlist.delete'), true)) {
        deletePlaylist(p.id).then(() => { cached.delete(p.id); pop(); }).catch((e) => toast(t(errKey(e))));
      }
    }, 0);
  });
}

// ---------- search ----------
function renderSearch(el) {
  if (!el.querySelector('#q')) {
    el.innerHTML = `<div class="hdr"><h1>${esc(t('m.tab.search'))}</h1></div>
      <div class="sbox"><label>${icon('search')}<input id="q" type="search" enterkeyhint="search" autocomplete="off" spellcheck="false"><button type="button" class="ib" id="qclear" hidden>${icon('x')}</button></label></div>
      <div id="results"></div>`;
    const q = el.querySelector('#q');
    let timer = 0;
    q.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(() => { state.q = q.value; results(el); }, 120); });
    q.addEventListener('keydown', (e) => { if (e.key === 'Enter') q.blur(); });
    el.querySelector('#qclear').onclick = () => { q.value = ''; state.q = ''; results(el); q.focus(); };
    el.addEventListener('scroll', () => { if (document.activeElement === q) q.blur(); }, { passive: true });
  }
  el.querySelector('#q').placeholder = t('m.searchPlaceholder');
  results(el);
}

function results(el) {
  const box = el.querySelector('#results');
  const q = state.q.trim();
  el.querySelector('#qclear').hidden = !q;
  if (!q) { box.innerHTML = `<p class="hint">${esc(t('m.searchHint'))}</p>`; return; }
  const g = groups();
  const artists = g.artists.filter((a) => a.name && matches({ t: a.name }, q)).slice(0, 6);
  const albums = g.albums.filter((a) => matches({ t: a.name }, q)).slice(0, 6);
  const songs = ctx.lib.songs.filter((s) => matches(s, q)).sort(byName((s) => s.t)).slice(0, 200);
  if (!artists.length && !albums.length && !songs.length) { box.innerHTML = `<p class="hint">${esc(t('m.noResults'))}</p>`; return; }
  box.innerHTML = `${artists.length ? `<div class="grp">${esc(t('nav.artists'))}</div>${artists.map((a, i) => `<button type="button" class="row round" data-ar="${i}">${groupCover(a.songs, a.name)}<span class="t"><b>${esc(a.name)}</b><span>${esc(t('meta.songs', { n: a.songs.length }))}</span></span></button>`).join('')}` : ''}
    ${albums.length ? `<div class="grp">${esc(t('nav.albums'))}</div>${albums.map((a, i) => `<button type="button" class="row" data-al="${i}">${groupCover(a.songs, a.name)}<span class="t"><b>${esc(a.name)}</b><span>${esc((a.artist || t('m.unknownArtist')) + ' · ' + t('meta.songs', { n: a.songs.length }))}</span></span></button>`).join('')}` : ''}
    ${songs.length ? `<div class="grp">${esc(t('nav.songs'))}</div><div id="srows">${songRows(songs)}</div>` : ''}`;
  box.onclick = (e) => {
    const b = e.target.closest('[data-ar],[data-al]');
    if (!b) return;
    if (b.dataset.ar != null) openGroup('artist', artists[+b.dataset.ar].name);
    else { const a = albums[+b.dataset.al]; openGroup('album', a.name, a.artist); }
  };
  const rows = box.querySelector('#srows');
  if (rows) bindSongs(rows, songs);
}

// ---------- settings ----------
let xfade = 0, normalize = false, netcovers = true, coverCounts = null, scanning = false, scanText = '', skipped = [];
const CROSSFADE = [0, 2, 4, 6, 8, 10, 12];
function renderSettings(el) {
  const sw = (id, on) => `<span class="sw${on ? ' on' : ''}" id="${id}"></span>`;
  const chev = icon('chev');
  const langName = store.get('langFollow', true) ? t('m.followSystem') : LANG_NAMES[lang()];
  const last = ctx.lib.scanned_at ? new Date(ctx.lib.scanned_at * 1000).toLocaleString(lang(), { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' }) : '';
  el.innerHTML = `<div class="hdr"><button type="button" class="ib back" id="back">${icon('back')}</button><h1 style="font-size:22px">${esc(t('settings.title'))}</h1></div>
    <div class="gl">${esc(t('m.set.playback'))}</div><div class="group">
      <button type="button" class="srow" id="xfade"><span class="t">${esc(t('settings.crossfade'))}<small>${esc(t('m.set.crossfadeHint'))}</small></span><span class="v">${esc(xfade ? t('settings.crossfadeSecs', { n: xfade }) : t('settings.crossfadeOff'))}${chev}</span></button>
      <button type="button" class="srow" id="norm"><span class="t">${esc(t('settings.normalize'))}<small>${esc(t('m.set.normalizeHint'))}</small></span>${sw('normsw', normalize)}</button>
    </div>
    <div class="gl">${esc(t('m.lyrics'))}</div><div class="group">
      <button type="button" class="srow" id="netease"><span class="t">${esc(t('settings.netease'))}<small>${esc(t('m.set.neteaseHint'))}</small></span>${sw('neteasesw', ly.netease)}</button>
    </div>
    <div class="gl">${esc(t('m.library'))}</div><div class="group">
      ${isAndroid || isMock ? `<button type="button" class="srow" id="folders"><span class="t">${esc(t('m.folders.title'))}<small>${esc(t('m.folders.summary', { n: ctx.lib.roots.length, k: skipped.length }))}</small></span><span class="v">${chev}</span></button>` : ''}
      <button type="button" class="srow" id="netcovers"><span class="t">${esc(t('settings.netcovers'))}<small id="netcoverinfo">${esc(netcovers && coverCounts && coverCounts.missing ? t('m.set.netcoversCount', coverCounts) : t('m.set.netcoversHint'))}</small></span>${sw('netcoversw', netcovers)}</button>
      <button type="button" class="srow" id="rescan"><span class="t">${esc(t('m.set.rescan'))}<small id="scaninfo">${esc(scanning ? scanText : t('m.set.rescanInfo', { n: ctx.lib.songs.length, when: last || '-' }))}</small></span><span class="v">${chev}</span></button>
      <button type="button" class="srow" id="dupsw"><span class="t">${esc(t('dup.title'))}<small>${esc(t('dup.hintShort'))}</small></span>${sw('dupswi', ctx.lib.merge !== false)}</button>
      ${ctx.lib.merge !== false && ctx.lib.dups.length ? `<button type="button" class="srow" id="dupbtn"><span class="t">${esc(t('dup.list'))}<small>${esc(spareCount(ctx.lib) ? t('dup.count', { n: spareCount(ctx.lib) }) : t('dup.apart'))}</small></span><span class="v">${chev}</span></button>` : ''}
      <button type="button" class="srow" id="hiddenbtn"><span class="t">${esc(t('hide.title'))}<small>${esc(ctx.lib.hidden.length ? t('hide.count', { n: ctx.lib.hidden.length }) : t('hide.none'))}</small></span><span class="v">${chev}</span></button>
      <button type="button" class="srow" id="backup"><span class="t">${esc(t('backup.title'))}<small>${esc(t('m.set.backupHint'))}</small></span><span class="v">${chev}</span></button>
    </div>
    <div class="gl">${esc(t('m.set.look'))}</div><div class="group">
      <button type="button" class="srow" id="themebtn"><span class="t">${esc(t('m.theme'))}<small>${esc(t('m.theme.' + theme() + 'Hint'))}</small></span><span class="v">${esc(t('m.theme.' + theme()))}${chev}</span></button>
    </div>
    <div class="gl">${esc(t('m.set.other'))}</div><div class="group">
      <button type="button" class="srow" id="langbtn"><span class="t">${esc(t('settings.language'))}</span><span class="v">${esc(langName)}${chev}</span></button>
      ${updateRow()}
    </div>
    <div class="about"><img src="img/logo.png" alt=""><b>${esc(t('settings.brand'))}</b><span id="ver"></span></div>`;
  el.querySelector('#back').onclick = pop;
  el.querySelector('#xfade').onclick = () => openSheet(`<div class="sh-title">${esc(t('settings.crossfade'))}</div>${CROSSFADE.map((n) => item(String(n), n === xfade ? 'check' : 'timer', n ? t('settings.crossfadeSecs', { n }) : t('settings.crossfadeOff'), n === xfade ? 'on' : '')).join('')}`,
    (act) => api.invoke('player_set_crossfade', { secs: +act }).then(() => { xfade = +act; el.parentNode && renderSettings(el); }).catch((e) => toast(String(e))));
  el.querySelector('#norm').onclick = () => api.invoke('sound_set_normalize', { enabled: !normalize }).then(() => { normalize = !normalize; renderSettings(el); }).catch((e) => toast(String(e)));
  el.querySelector('#netease').onclick = () => setNetease(!ly.netease).then(() => renderSettings(el)).catch((e) => toast(String(e)));
  el.querySelector('#netcovers').onclick = () => api.invoke('cover_set_online', { online: !netcovers }).then(() => { netcovers = !netcovers; renderSettings(el); }).catch((e) => toast(String(e)));
  el.querySelector('#rescan').onclick = () => startScan();
  bindUpdateRow(el);
  api.invoke('cover_settings').then((c) => {
    coverCounts = c;
    const info = el.querySelector('#netcoverinfo');
    if (info && c && c.online && c.missing) info.textContent = t('m.set.netcoversCount', c);
  }).catch(() => {});
  const fb = el.querySelector('#folders');
  if (fb) fb.onclick = () => push('home', renderFolders);
  el.querySelector('#backup').onclick = () => backupSheet();
  el.querySelector('#hiddenbtn').onclick = () => push('home', renderHidden);
  el.querySelector('#dupsw').onclick = () => api.invoke('set_merge_duplicates', { on: ctx.lib.merge === false })
    .then(loadLibrary).then(() => { if (el.parentNode) renderSettings(el); }).catch((e) => toast(String(e)));
  const db = el.querySelector('#dupbtn');
  if (db) db.onclick = () => push('home', renderDups);
  el.querySelector('#themebtn').onclick = () => openSheet(`<div class="sh-title">${esc(t('m.theme'))}</div>${THEMES.map((k) => `<button type="button" class="sh-item theme-opt${k === theme() ? ' on' : ''}" data-act="${k}"><span class="swatch sw-${k}"><i></i><i></i><i></i></span><span class="t"><b>${esc(t('m.theme.' + k))}</b><small>${esc(t('m.theme.' + k + 'Hint'))}</small></span>${k === theme() ? icon('check') : ''}</button>`).join('')}`,
    (act) => setTheme(act));
  el.querySelector('#langbtn').onclick = () => {
    const follow = store.get('langFollow', true);
    const opts = [['auto', t('m.followSystem'), follow], ...LANGS.map((l) => [l, LANG_NAMES[l], !follow && lang() === l])];
    openSheet(`<div class="sh-title">${esc(t('settings.language'))}</div>${opts.map(([k, label, on]) => item(k, on ? 'check' : 'info', label, on ? 'on' : '')).join('')}`, (act) => {
      store.set('langFollow', act === 'auto');
      setLanguage(act === 'auto' ? detectLang(navigator.language) : act).then(() => repaintAll());
    });
  };
  const ver = globalThis.__TAURI__ && globalThis.__TAURI__.app;
  if (ver) ver.getVersion().then((v) => { const s = el.querySelector('#ver'); if (s) s.textContent = v; }).catch(() => {});
}

// ---------- music folders (Android) ----------
const STORAGE = '/storage/emulated/0';
const under = (p, dir) => p === dir || p.startsWith(dir.replace(/\/+$/, '') + '/');
/** "Music/Rock" for a folder in shared storage; the storage itself is "Phone storage". */
function folderName(p) {
  if (p === STORAGE) return t('m.folders.storage');
  return p.startsWith(STORAGE + '/') ? p.slice(STORAGE.length + 1) : p;
}

function renderFolders(el) {
  const roots = ctx.lib.roots;
  const x = icon('x');
  el.innerHTML = `<div class="hdr"><button type="button" class="ib back" id="back">${icon('back')}</button><h1 style="font-size:22px">${esc(t('m.folders.title'))}</h1></div>
    <p class="hint" style="padding:0 6px 4px">${esc(t('m.folders.intro'))}</p>
    <div class="gl">${esc(t('m.folders.scan'))}</div><div class="group">
      ${roots.map((r) => `<div class="srow"><span class="t">${esc(folderName(r.path))}<small>${esc(t('settings.folderCount', { n: r.count }))}</small></span><button type="button" class="ib" data-rmroot="${r.id}" aria-label="${esc(t('m.remove'))}">${x}</button></div>`).join('')}
      <button type="button" class="srow" id="addroot"><span class="t">${esc(t('m.folders.add'))}</span><span class="v">${icon('plus')}</span></button>
    </div>
    <div class="gl">${esc(t('m.folders.skip'))}</div><div class="group">
      ${skipped.map((p, i) => `<div class="srow"><span class="t">${esc(folderName(p))}</span><button type="button" class="ib" data-rmskip="${i}" aria-label="${esc(t('m.remove'))}">${x}</button></div>`).join('')}
      <button type="button" class="srow" id="addskip"><span class="t">${esc(t('m.folders.addSkip'))}<small>${esc(t('m.folders.skipHint'))}</small></span><span class="v">${icon('plus')}</span></button>
    </div>`;
  el.querySelector('#back').onclick = pop;
  el.querySelector('#addroot').onclick = () => push('home', (p) => renderPicker(p, 'root'));
  el.querySelector('#addskip').onclick = () => push('home', (p) => renderPicker(p, 'skip'));
  el.querySelectorAll('[data-rmroot]').forEach((b) => { b.onclick = () => removeFolder(roots.find((r) => r.id === +b.dataset.rmroot)); });
  el.querySelectorAll('[data-rmskip]').forEach((b) => { b.onclick = () => setSkipped(skipped.filter((_, i) => i !== +b.dataset.rmskip)); });
}

// ---------- duplicate songs ----------
function renderDups(el) {
  const groups = dupGroups(ctx.lib);
  const where = (s) => {
    const r = ctx.lib.roots.find((x) => x.id === s.r);
    return r ? `${folderName(r.path)}/${s.p}` : s.p;
  };
  const tag = (s) => `<span class="qtag${quality(s) === 'lossless' ? ' ll' : ''}">${esc(fmtLabel(s))} ${esc(quality(s) === 'lossless' ? t('q.badgeLossless') : s.br + 'k')}</span>`;
  el.innerHTML = `<div class="hdr"><button type="button" class="ib back" id="back">${icon('back')}</button><h1 style="font-size:22px">${esc(t('dup.list'))}</h1></div>
    <p class="hint" style="padding:0 6px 4px">${esc(t('dup.pageHint'))}</p>
    ${groups.length ? groups.map((g) => `<div class="dupg-h"><span class="t">${esc(g.songs[0].t)}<small>${esc([g.songs[0].a, mmss(g.songs[0].s), t('dup.files', { n: g.songs.length })].filter(Boolean).join(' · '))}</small></span>
      <button type="button" class="dupg-act" data-dsplit="${esc(g.k)}" data-on="${g.split ? 0 : 1}">${esc(t(g.split ? 'dup.merge' : 'dup.split'))}</button></div>
      <div class="group">${g.songs.map((s, i) => `<div class="srow"><span class="t">${tag(s)}<small>${esc(where(s))}</small></span>${
        g.split ? '' : i === 0 ? `<span class="dup-on">${esc(t('dup.inUse'))}</span>` : `<button type="button" class="btn" data-dkeep="${esc(s.id)}">${esc(t('dup.use'))}</button>`}</div>`).join('')}</div>`).join('')
    : `<p class="hint">${esc(t('dup.none'))}</p>`}`;
  el.querySelector('#back').onclick = pop;
  const act = (cmd, args) => api.invoke(cmd, args).then(loadLibrary).then(() => el.parentNode && renderDups(el)).catch((e) => toast(String(e)));
  el.querySelectorAll('[data-dkeep]').forEach((b) => { b.onclick = () => { b.disabled = true; act('dup_keep', { songId: b.dataset.dkeep }); }; });
  el.querySelectorAll('[data-dsplit]').forEach((b) => { b.onclick = () => { b.disabled = true; act('dup_split', { key: b.dataset.dsplit, split: b.dataset.on === '1' }); }; });
}

// ---------- hidden songs ----------
function renderHidden(el) {
  const list = ctx.lib.hidden;
  el.innerHTML = `<div class="hdr"><button type="button" class="ib back" id="back">${icon('back')}</button><h1 style="font-size:22px">${esc(t('hide.title'))}</h1></div>
    <p class="hint" style="padding:0 6px 4px">${esc(t('hide.hint'))}</p>
    ${list.length ? `<div class="group">
      ${list.map((s, i) => `<div class="srow"><span class="t">${esc(s.t)}<small>${esc([artistOf(s), s.p].filter(Boolean).join(' · '))}</small></span><button type="button" class="btn" data-unhide="${i}">${esc(t('hide.restore'))}</button></div>`).join('')}
    </div>
    ${list.length > 1 ? `<div class="group" style="margin-top:12px"><button type="button" class="srow" id="unhideall"><span class="t">${esc(t('hide.restoreAll'))}</span></button></div>` : ''}`
    : `<p class="hint">${esc(t('hide.none'))}</p>`}`;
  el.querySelector('#back').onclick = pop;
  const unhide = async (ids) => {
    try {
      await api.invoke('set_songs_hidden', { songIds: ids, hide: false });
      await loadLibrary();
      toast(t('hide.restored', { n: ids.length }));
    } catch (e) { toast(String(e)); }
  };
  el.querySelectorAll('[data-unhide]').forEach((b) => { b.onclick = () => { b.disabled = true; unhide([list[+b.dataset.unhide].id]); }; });
  const all = el.querySelector('#unhideall');
  if (all) all.onclick = () => unhide(list.map((s) => s.id));
}

async function removeFolder(r) {
  if (!r) return;
  if (!(await confirmSheet(t('m.folders.removeTitle', { name: folderName(r.path) }), t('m.folders.removeText', { n: r.count }), t('m.remove'), true))) return;
  try {
    await api.invoke('remove_root', { id: r.id });
    await loadLibrary();
  } catch (e) { toast(String(e)); }
}

async function setSkipped(list) {
  try {
    skipped = await api.invoke('set_excluded_folders', { paths: list });
    repaintAll();
    startScan();
  } catch (e) { toast(String(e)); }
}

/** Picks a folder in shared storage: `mode` 'root' adds it to the library, 'skip' leaves it out. */
function renderPicker(el, mode, page) {
  const st = el._pick || (el._pick = { path: STORAGE, list: null, err: '' });
  const pathName = folderName(st.path);
  const rows = st.list ? st.list.dirs.map((d, i) => `<button type="button" class="srow" data-dir="${i}"><span class="t">${esc(d.name)}</span><span class="v">${icon('chev')}</span></button>`).join('') : '';
  el.innerHTML = `<div class="hdr"><button type="button" class="ib back" id="back">${icon('back')}</button><h1 style="font-size:20px">${esc(t(mode === 'root' ? 'm.folders.pickRoot' : 'm.folders.pickSkip'))}</h1></div>
    <div class="group">
      ${st.list && st.list.parent ? `<button type="button" class="srow" id="up"><span class="t">${esc(t('m.folders.up'))}</span><span class="v">${icon('back')}</span></button>` : ''}
      <div class="srow"><span class="t"><b>${esc(pathName)}</b></span><button type="button" class="btn pri" id="choose">${esc(t('m.folders.choose'))}</button></div>
    </div>
    <div class="gl"></div><div class="group">${rows || `<p class="hint">${esc(st.err ? t(st.err) : st.list ? t('m.folders.noSub') : t('m.folders.loading'))}</p>`}</div>`;
  const go = (path) => {
    st.path = path; st.list = null; st.err = '';
    renderPicker(el, mode);
    api.invoke('android_list_dirs', { path }).then((l) => { if (st.path === path) { st.list = l; renderPicker(el, mode); } })
      .catch((e) => { if (st.path === path) { st.err = String(e).startsWith('m.') ? String(e) : 'm.folders.unreadable'; renderPicker(el, mode); } });
  };
  el.querySelector('#back').onclick = pop;
  const up = el.querySelector('#up');
  if (up) up.onclick = () => go(st.list.parent);
  el.querySelectorAll('[data-dir]').forEach((b) => { b.onclick = () => go(st.list.dirs[+b.dataset.dir].path); });
  el.querySelector('#choose').onclick = () => (mode === 'root' ? chooseRoot(st.path) : chooseSkip(st.path));
  if (!st.list && !st.err && !st.loading) { st.loading = true; go(st.path); }
}

async function chooseRoot(path) {
  const roots = ctx.lib.roots;
  if (roots.some((r) => r.path === path)) { toast(t('m.folders.already')); return; }
  const outer = roots.filter((r) => under(path, r.path));
  if (outer.length) {
    // e.g. the whole phone is scanned and Music is picked: scan only Music from now on
    const ok = await confirmSheet(t('m.folders.onlyTitle', { name: folderName(path) }), t('m.folders.onlyText', { outer: folderName(outer[0].path), name: folderName(path) }), t('m.ok'));
    if (!ok) return;
  }
  try {
    await api.invoke('add_roots', { paths: [path] });
    // folders now covered by the new one, and the one it replaces
    for (const r of roots) if (r.path !== path && (under(r.path, path) || outer.includes(r))) await api.invoke('remove_root', { id: r.id });
    await loadLibrary();
    pop();
    startScan();
  } catch (e) { toast(String(e)); }
}

async function chooseSkip(path) {
  if (ctx.lib.roots.some((r) => r.path === path)) { toast(t('m.folders.skipRoot')); return; }
  if (!ctx.lib.roots.some((r) => under(path, r.path))) { toast(t('m.folders.notScanned')); return; }
  if (!skipped.includes(path)) await setSkipped([...skipped, path]);
  pop();
}

/**
 * Asks once where the songs are: the whole phone, or only folders the user picks (more can be
 * added later in Settings > Music folders). Shown after the music permission is first granted,
 * and once to phones that already scan the whole storage.
 */
function askScope() {
  store.set('scopeAsked', true);
  const opt = (act, title, hint) => `<button type="button" class="sh-item theme-opt" data-act="${act}">${icon(act === 'all' ? 'lib' : 'plus')}<span class="t"><b>${esc(title)}</b><small>${esc(hint)}</small></span></button>`;
  openSheet(`<div class="sh-title">${esc(t('m.scope.title'))}</div><p class="sh-text">${esc(t('m.scope.text'))}</p>
    ${opt('pick', t('m.scope.pick'), t('m.scope.pickHint'))}${opt('all', t('m.scope.all'), t('m.scope.allHint'))}`, (act) => {
    if (act === 'pick') {
      showTab('home');
      popToRoot('home');
      push('home', (p) => renderPicker(p, 'root'));
    } else if (act === 'all' && !ctx.lib.roots.some((r) => r.path === STORAGE)) {
      api.invoke('add_roots', { paths: [STORAGE] }).then(() => loadLibrary()).then(() => startScan()).catch((e) => toast(String(e)));
    }
  });
}

function startScan() {
  if (scanning) return;
  scanning = true;
  scanText = t('m.scanning');
  repaintScan();
  api.invoke('start_scan', {}).catch((e) => { scanning = false; toast(String(e)); repaintScan(); });
}
function repaintScan() {
  const info = document.getElementById('scaninfo');
  if (info) info.textContent = scanText;
  const p = document.getElementById('scanprog');
  if (p) p.textContent = scanText; else if (stacks.home[0] && !ctx.lib.songs.length) stacks.home[0].paint();
}

async function backupSheet() {
  let list = [];
  try { list = await api.invoke('backup_list'); } catch (e) { console.error('backup_list', e); }
  const when = (b) => new Date(b.created * 1000).toLocaleString(lang(), { year: 'numeric', month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' });
  openSheet(`<div class="sh-title">${esc(t('backup.title'))}</div><p class="sh-text">${esc(t('m.set.backupLong'))}</p>
    ${item('now', 'check', t('backup.now'))}
    ${list.length ? `<div class="grp">${esc(t('m.set.restoreFrom'))}</div>${list.slice(0, 10).map((b, i) => `<button type="button" class="sh-item" data-act="r${i}">${icon('refresh')}<span>${esc(when(b))}</span><span class="r">${esc(t('backup.playlists', { n: b.playlists }))}</span></button>`).join('')}` : `<p class="hint">${esc(t('backup.none'))}</p>`}`, (act) => {
    if (act === 'now') { api.invoke('backup_now').then(() => toast(t('backup.done'))).catch((e) => toast(t(errKey(e)))); return; }
    const b = list[+act.slice(1)];
    setTimeout(async () => {
      if (!(await confirmSheet(t('backup.confirmTitle'), t('backup.confirmText', { when: when(b) }), t('backup.restore')))) return;
      api.invoke('backup_restore', { file: b.file }).then(() => toast(t('m.restored'))).catch((e) => toast(t(errKey(e))));
    }, 0);
  });
}

// ---------- data ----------
async function loadLibrary() {
  const lib = await api.invoke('get_library');
  ctx.lib = { roots: lib.roots || [], songs: lib.songs || [], hidden: lib.hidden || [], scanned_at: lib.scanned_at,
    merge: lib.merge !== false, dups: lib.dups || [], copies: lib.copies || [] };
  // hidden songs stay out of the library lists but still play from playlists and the queue;
  // a spare copy of a merged song stands for the copy that is shown
  ctx.byId = songIndex(ctx.lib);
  ctx.caps = { ffmpeg: !!lib.ffmpeg };
  repaintAll();
  refreshPlayer();
}

// Covers found online for songs without one: show them without reloading the library.
let coverPaint = 0;
function coversFound({ ids }) {
  let changed = false;
  for (const id of ids || []) {
    const s = ctx.byId && ctx.byId.get(id);
    if (s && !s.pc) { s.pc = 3; changed = true; }
  }
  if (!changed) return;
  clearTimeout(coverPaint);
  coverPaint = setTimeout(() => { repaintAll(); refreshPlayer(); }, 400);
}

async function boot() {
  initPlatform();
  if (!isMock && store.get('langFollow', true)) try { localStorage.removeItem('linger.lang'); } catch (_) { /* ignore */ }
  await initI18n(isMock ? new URLSearchParams(location.search).get('lang') || undefined : undefined);
  applyI18n();
  initSheet();
  for (const b of $('nav').querySelectorAll('[data-tab]')) b.onclick = () => (b.dataset.tab === tab ? popToRoot(tab) : showTab(b.dataset.tab));
  // landscape and car screens: settings sits in the side rail (on a phone it is the gear on the home page)
  $('navset').onclick = () => { showTab('home'); popToRoot('home'); push('home', renderSettings); };
  window.__lingerBack = back;
  stacks.home.push(makePage(renderHome));
  stacks.lib.push(makePage(renderLibrary));
  stacks.pl.push(makePage(renderPlaylists));
  stacks.search.push(makePage(renderSearch));
  for (const k of TABS) $('stage').append(stacks[k][0].el);
  showTab('home');
  ctx.playlistsChanged = () => { cached.clear(); repaintAll(); paintFav(); };
  await initPlaylists(ctx).catch((e) => console.error('playlists', e));
  await loadLibrary().catch((e) => { console.error('get_library', e); toast(String(e)); });
  api.listen('covers://found', coversFound);
  initLyrics();
  await initPlayer(ctx);
  songMenuForNow(songMenu);
  let lastId = null, lastPlaying = null;
  onPlayer((ps) => {
    if (ps.id === lastId && ps.playing === lastPlaying) return;
    lastId = ps.id; lastPlaying = ps.playing;
    if (stacks.home[0]) stacks.home[0].paint();
    for (const k of TABS) for (const p of stacks[k].slice(1)) markNow(p.el);
    markNow(stacks.lib[0].el); markNow(stacks.search[0].el);
  });
  systemBars();
  api.invoke('player_crossfade').then((n) => { xfade = n || 0; }).catch(() => {});
  api.invoke('sound_settings').then((s) => { normalize = !!(s && s.normalize); }).catch(() => {});
  api.invoke('cover_settings').then((c) => { netcovers = !!(c && c.online); coverCounts = c; }).catch(() => {});
  api.invoke('excluded_folders').then((v) => { skipped = v || []; }).catch(() => {});
  api.listen('scan://progress', ({ done, total }) => { scanning = true; scanText = t('scan.progress', { done, total }); repaintScan(); });
  api.listen('scan://finished', ({ renamed, merged = 0 }) => {
    scanning = false;
    scanText = '';
    // only say so when songs were really added or removed (a scan runs at every launch);
    // spare copies of merged songs count too, so merging is not removing
    const before = libraryIds(ctx.lib);
    loadLibrary().then(() => {
      const { added, removed } = libraryChange(before, libraryIds(ctx.lib), renamed);
      // duplicates merged for the first time: said once, with a way to see them
      if (merged) toast(t('dup.found', { n: merged }), 6000, { label: t('scan.view'), run: () => push('home', renderDups) });
      else if (added && removed) toast(t('m.scanChanged', { a: added, r: removed }));
      else if (added) toast(t('m.scanAdded', { n: added }));
      else if (removed) toast(t('m.scanRemoved', { n: removed }));
    });
  });
  onLanguage(() => { applyI18n(); repaintAll(); refreshPlayer(); });
  loadTop();
  initPhoneUpdate();
  reportReady();
  if (isMock) devShot(new URLSearchParams(location.search).get('go'));
  if (isAndroid) {
    const access = await api.invoke('android_music_access').catch(() => null);
    if (access && access.granted) {
      if (access.ask || access.cleaning) api.invoke('excluded_folders').then((v) => { skipped = v || []; }).catch(() => {});
      if (access.cleaning) { scanning = true; scanText = t('m.scanning'); repaintScan(); }
      // first launch, or a phone that has been scanning all of its storage since before this question
      const wholeOnly = ctx.lib.roots.length === 1 && ctx.lib.roots[0].path === STORAGE;
      if (access.ask || (wholeOnly && !store.get('scopeAsked', false))) askScope();
    }
    else if (access && !access.granted) toast(t('m.needPermission'), 6000);
  }
}

/** Highlights the playing song in already-rendered rows without rebuilding them. */
function markNow(el) {
  const id = playerState().id;
  el.querySelectorAll('.row[data-id]').forEach((r) => r.classList.toggle('on', r.dataset.id === id));
}

/** Browser preview only (?go=...): opens one screen for screenshots. */
function devShot(go) {
  if (!go) return;
  document.documentElement.classList.add('shot');
  const songs = sortedSongs();
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  (async () => {
    const at = new URLSearchParams(location.search).get('at');
    if (/^(np|lyrics|queue|timer|playing)/.test(go) || at) { playSongs(songs, +(at || 3)); await wait(400); }
    if (go === 'playing') return;
    if (go === 'np') openNowPlaying();
    else if (go === 'lyrics') { await api.invoke('player_seek', { secs: 21 }); openNowPlaying(true); }
    else if (go === 'queue') { openNowPlaying(); await wait(300); $('npqueue').click(); }
    else if (go === 'lib' || go === 'albums' || go === 'artists') { state.libTab = go === 'lib' ? 'songs' : go; stacks.lib[0].paint(); showTab('lib'); }
    else if (go === 'menu') { showTab('lib'); songMenu(songs[2]); }
    else if (go === 'album') { const a = groups().albums[1]; openGroup('album', a.name, a.artist); }
    else if (go === 'artist') openGroup('artist', groups().artists[0].name);
    else if (go === 'pl') showTab('pl');
    else if (go.startsWith('recap')) { if (go !== 'recap') recapKind = go.slice(6); openRecap(); }
    else if (go === 'fav') { showTab('pl'); openPlaylist(FAV); }
    else if (go === 'settings') push('home', renderSettings);
    else if (go === 'theme') { push('home', renderSettings); setTimeout(() => document.getElementById('themebtn').click(), 50); }
    else if (go === 'hidden') { push('home', renderSettings); push('home', renderHidden); }
    else if (go === 'folders') { push('home', renderSettings); push('home', renderFolders); }
    else if (go === 'picker') { push('home', renderSettings); push('home', renderFolders); push('home', (p) => renderPicker(p, 'root')); }
    else if (go === 'scope') askScope();
    else if (go.startsWith('search')) { showTab('search'); const q = document.getElementById('q'); q.value = go.slice(7) || ''; state.q = q.value; results(stacks.search[0].el); q.blur(); }
  })();
}

boot();
