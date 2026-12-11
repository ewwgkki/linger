// Listening recap: most played songs, artists and albums of the last 30 days, and this year's totals.
import { t, lang } from '../i18n.js';
import { api } from '../api.js';
import { esc, icon } from '../util.js';
import { art } from './songs.js';

const DAY = 86400;
/** Stats shown last, so a page re-opened while loading is not blank. */
let cached = null;
let token = 0;

/** Unix seconds: 30 days before `now`, and January 1 of `now`'s year, in local time. */
export function windows(now = new Date()) {
  const recent = Math.floor(now.getTime() / 1000) - 30 * DAY;
  const year = Math.floor(new Date(now.getFullYear(), 0, 1).getTime() / 1000);
  return { recent, year };
}

/** "3 hr 20 min", or minutes only under an hour. */
export function durationText(secs) {
  const mins = Math.round(Math.max(0, secs) / 60);
  const h = Math.floor(mins / 60), m = mins % 60;
  if (!h) return t('recap.minutes', { n: m });
  return m ? t('recap.hoursMinutes', { h, m }) : t('recap.hours', { n: h });
}

/** What the page shows; `empty` when nothing was played this year or lately. */
export function recapModel(stats) {
  const s = stats || {};
  const songs = s.songs || [], artists = s.artists || [], albums = s.albums || [];
  return {
    empty: !(s.year_plays > 0) && !songs.length,
    songs, artists, albums,
    yearPlays: s.year_plays || 0,
    yearTime: durationText(s.year_secs || 0),
    yearTop: s.year_top || null,
  };
}

/** Library songs that carry a cover, looked up by artist and by album name. */
function coverIndex(ctx) {
  const byArtist = new Map(), byAlbum = new Map();
  for (const s of ctx.lib.songs) {
    if (!s.pc) continue;
    if (s.a && !byArtist.has(s.a)) byArtist.set(s.a, s);
    if (s.b && !byAlbum.has(s.b)) byAlbum.set(s.b, s);
  }
  return { byArtist, byAlbum };
}

/** One shape for the three lists: name, sub line, plays, a song for the cover, and what a click opens. */
function rowsOf(kind, m, ctx, cv) {
  if (kind === 'songs') return m.songs.map((s) => ({ name: s.title, sub: s.artist, plays: s.plays, cover: ctx.songsById.get(s.id), play: ctx.songsById.has(s.id) ? s.id : null, artist: s.artist }));
  if (kind === 'artists') return m.artists.map((a) => ({ name: a.name, sub: '', plays: a.plays, cover: cv.byArtist.get(a.name), open: ['artist', a.name] }));
  return m.albums.map((a) => ({ name: a.name, sub: a.artist, plays: a.plays, cover: cv.byAlbum.get(a.name), open: ['album', a.name] }));
}
const KIND_ICON = { songs: 'note', artists: 'mic', albums: 'disc' };
const nameBtn = (r, cls = '') => r.play ? `<button class="link ${cls}" data-recap-play="${esc(r.play)}">${esc(r.name)}</button>`
  : r.open ? `<button class="link ${cls}" data-${r.open[0]}="${esc(r.open[1])}">${esc(r.name)}</button>` : `<span class="${cls}">${esc(r.name)}</span>`;
const subBtn = (r) => !r.sub ? '' : r.artist ? `<button class="link sub" data-artist="${esc(r.artist)}">${esc(r.sub)}</button>` : `<span class="sub">${esc(r.sub)}</span>`;
const playsTxt = (n) => esc(t('recap.plays', { n }));
const rArt = (kind, r, cls) => art(r.cover, KIND_ICON[kind], `${cls}${kind === 'artists' ? ' round' : ''}`);

/* Year card on top, then the last 30 days in three ranked columns; No.1 of each gets a big cover. */
function column(kind, rows) {
  if (!rows.length) return `<section class="ra-col"><h3>${esc(t('recap.' + kind))}</h3><p class="rc-none">${esc(t('recap.nothingRecent'))}</p></section>`;
  const [first, ...rest] = rows;
  const lead = `<div class="ra-lead">${rArt(kind, first, 'ra-lart')}<div class="ra-ltxt"><span class="ra-one">No.1</span>${nameBtn(first, 'ra-lname')}${subBtn(first)}<span class="ra-c">${playsTxt(first.plays)}</span></div></div>`;
  const li = rest.map((r, k) => `<li><span class="ra-n">${k + 2}</span>${rArt(kind, r, 'ra-art')}<span class="ra-main">${nameBtn(r)}${subBtn(r)}</span><span class="ra-c">${r.plays}</span></li>`).join('');
  return `<section class="ra-col"><h3>${esc(t('recap.' + kind))}</h3>${lead}<ol class="ra-list">${li}</ol></section>`;
}
function body(m, ctx, cv, year) {
  const top = m.yearTop ? ctx.songsById.get(m.yearTop.id) : null;
  const topCard = m.yearTop ? `<div class="ra-top">${art(top, 'note', 'ra-tart')}<div><span class="ra-lab">${esc(t('recap.yearTop'))}</span>
    ${nameBtn({ name: m.yearTop.title, play: top ? m.yearTop.id : null }, 'ra-tname')}${m.yearTop.artist ? `<button class="link sub" data-artist="${esc(m.yearTop.artist)}">${esc(m.yearTop.artist)}</button>` : ''}</div></div>` : '';
  const yr = `<section class="ra-year"><div class="ra-stats"><span class="ra-yr">${esc(t('recap.year', { year }))}</span>
    <div class="ra-nums"><span><b>${m.yearPlays.toLocaleString(lang())}</b><i>${esc(t('recap.yearPlays', { n: m.yearPlays }))}</i></span><span><b>${esc(m.yearTime)}</b><i>${esc(t('recap.yearTime'))}</i></span></div></div>${topCard}</section>`;
  const cols = ['songs', 'artists', 'albums'].map((k) => column(k, rowsOf(k, m, ctx, cv))).join('');
  return `${yr}<h2 class="ra-h">${esc(t('recap.recent'))}</h2><div class="ra-cols">${cols}</div>`;
}

function paint(el, ctx, stats) {
  const m = recapModel(stats);
  const year = new Date().getFullYear();
  const hero = `<section class="hero rc-hero"><div class="hero-txt"><h1>${esc(t('recap.title'))}</h1>
    <div class="meta">${esc(t('recap.kicker'))} · ${esc(t('recap.local'))}</div></div></section>`;
  if (!stats) { el.innerHTML = hero; return; }
  if (m.empty) {
    el.innerHTML = hero + `<div class="empty">${icon('note')}<p>${esc(t('recap.empty'))}</p></div>`;
    return;
  }
  const cv = coverIndex(ctx);
  el.innerHTML = `${hero}<div class="rc">${body(m, ctx, cv, year)}</div>`;
  el.querySelectorAll('[data-recap-play]').forEach((b) => {
    b.onclick = (e) => {
      e.stopPropagation();
      const song = ctx.songsById.get(b.dataset.recapPlay);
      if (song) ctx.playList([song], 0, false);
    };
  });
}

/** Draws the page now (with the last stats) and again when fresh stats arrive. */
export function renderRecap(el, ctx) {
  const mine = ++token;
  paint(el, ctx, cached);
  const { recent, year } = windows();
  api.invoke('recap_stats', { recentSince: recent, yearSince: year }).then((s) => {
    cached = s;
    if (mine === token && ctx.state.tab === 'recap') paint(el, ctx, s);
  }).catch((e) => console.error('recap_stats', e));
}

/** A play was just counted: refresh the page if it is open. */
export function initRecap(ctx) {
  api.listen('recap://changed', () => { if (ctx.state.tab === 'recap') renderRecap(document.getElementById('view'), ctx); });
}
