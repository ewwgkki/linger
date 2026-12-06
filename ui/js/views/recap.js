// Listening recap: most played songs, artists and albums of the last 30 days, and this year's totals.
import { t, lang } from '../i18n.js';
import { api } from '../api.js';
import { esc, icon } from '../util.js';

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

function list(titleKey, rows, row) {
  const body = rows.length
    ? `<ol class="rc-list">${rows.map((r, k) => `<li><span class="rc-n">${k + 1}</span>${row(r)}<span class="rc-c">${esc(t('recap.plays', { n: r.plays }))}</span></li>`).join('')}</ol>`
    : `<p class="rc-none">${esc(t('recap.nothingRecent'))}</p>`;
  return `<section class="rc-col"><h2>${esc(t(titleKey))}</h2>${body}</section>`;
}

function songRow(s, ctx) {
  const inLib = ctx.songsById.has(s.id);
  const title = inLib ? `<button class="link" data-recap-play="${esc(s.id)}">${esc(s.title)}</button>` : `<span>${esc(s.title)}</span>`;
  const by = s.artist ? `<button class="link sub" data-artist="${esc(s.artist)}">${esc(s.artist)}</button>` : '';
  return `<span class="rc-main">${title}${by}</span>`;
}

function paint(el, ctx, stats) {
  const m = recapModel(stats);
  const year = new Date().getFullYear();
  const hero = `<section class="hero"><div class="hero-txt"><span class="kicker">${esc(t('recap.kicker'))}</span><h1>${esc(t('recap.title'))}</h1>
    <div class="meta">${esc(t('recap.local'))}</div></div></section>`;
  if (!stats) { el.innerHTML = hero; return; }
  if (m.empty) {
    el.innerHTML = hero + `<div class="empty">${icon('note')}<p>${esc(t('recap.empty'))}</p></div>`;
    return;
  }
  const top = m.yearTop ? `<div class="rc-top">${esc(t('recap.yearTop'))}<b>${esc(m.yearTop.title)}</b>${m.yearTop.artist ? ` · ${esc(m.yearTop.artist)}` : ''}</div>` : '';
  const card = `<section class="rc-year"><span class="kicker">${esc(t('recap.year', { year }))}</span>
    <div class="rc-big"><span><b>${m.yearPlays.toLocaleString(lang())}</b>${esc(t('recap.yearPlays', { n: m.yearPlays }))}</span><span><b>${esc(m.yearTime)}</b>${esc(t('recap.yearTime'))}</span></div>${top}</section>`;
  const cols = list('recap.songs', m.songs, (s) => songRow(s, ctx))
    + list('recap.artists', m.artists, (a) => `<span class="rc-main"><button class="link" data-artist="${esc(a.name)}">${esc(a.name)}</button></span>`)
    + list('recap.albums', m.albums, (a) => `<span class="rc-main"><button class="link" data-album="${esc(a.name)}">${esc(a.name)}</button>${a.artist ? `<span class="sub">${esc(a.artist)}</span>` : ''}</span>`);
  el.innerHTML = `${hero}${card}<h3 class="rc-h">${esc(t('recap.recent'))}</h3><div class="rc-cols">${cols}</div>`;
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
