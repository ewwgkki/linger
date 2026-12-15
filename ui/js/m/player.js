// Phone player: mirrors the backend player (`player://state` / `player://pos`), drives the mini bar,
// the full-screen page (record + lyrics), the play queue sheet and the sleep timer.
import { api, isMock } from '../api.js';
import { t } from '../i18n.js';
import { esc, mmss, playable } from '../util.js';
import { ly, subscribe, holdView, reload, nowMs, isPlaying, onClock, onSong, onPos, seekTo } from '../lyrics.js';
import { paletteColors, seekTarget, scrollGate } from '../lyricsmodel.js';
import { renderLines } from '../lyricslines.js';
import { pl, FAV } from '../playlists.js';
import { $, icon, cover, toast, openSheet, closeSheet } from './ui.js';
import { openLyricFinder } from './finder.js';

const REPEAT_NEXT = { all: 'one', one: 'all' };
const PLAY_ALL_SHUF = 'linger.m.playAllShuffle';
let ctx = null;
let ps = { id: null, playing: false, pos: 0, dur: 0, shuffle: false, repeat: 'all' };
let dragging = false;
let holdPosUntil = 0;
const listeners = new Set();

export const playerState = () => ps;
/** `fn()` after every state change (song, play/pause). */
export const onPlayer = (fn) => listeners.add(fn);
const call = (cmd, args) => api.invoke(cmd, args).catch((e) => { console.error(cmd, e); });
const song = (id) => (id && ctx.byId.get(id)) || null;
export const isFav = (id) => pl.favItems.some((x) => x.id === id);

/** Plays `list` (songs) from index `start`; unplayable songs are left out. Returns the id of the first song played. */
export function playSongs(list, start = 0, shuffle = false) {
  const first = list[start];
  const ok = list.filter((s) => playable(s, ctx.caps));
  if (!ok.length) { toast(t('m.nothingPlayable')); return; }
  const at = shuffle ? Math.floor(Math.random() * ok.length) : Math.max(0, first ? ok.indexOf(first) : 0);
  call('player_play_list', { ids: ok.map((s) => s.id), start: at, shuffle });
  return ok[at].id; // the song that plays first (a shuffled queue starts from `start` too)
}
/** Home "Play all": the whole library in order (or shuffled, if that was last picked on the
 *  now-playing page), repeat all, then straight to the spinning record. */
export async function playAll(list) {
  const shuffle = localStorage.getItem(PLAY_ALL_SHUF) === '1';
  const ok = list.filter((s) => playable(s, ctx.caps));
  if (!ok.length) { toast(t('m.nothingPlayable')); return; }
  if (ps.repeat === 'one') await call('player_set_repeat', { mode: 'all' });
  if (!shuffle && ps.shuffle) await call('player_set_shuffle', { on: false }); // play_list keeps shuffle on otherwise
  await call('player_play_list', { ids: ok.map((s) => s.id), start: shuffle ? Math.floor(Math.random() * ok.length) : 0, shuffle });
  await api.invoke('player_state').then(applyState).catch(() => {});
  openNowPlaying();
}
export const queueSongs = (ids, next) => call('player_queue_add', { ids, next }).then(() => toast(t(next ? 'm.queuedNext' : 'm.queued')));
export const toggle = () => { if (ps.id) call('player_toggle'); };
export function setFav(ids, on) {
  return api.invoke('set_favorite', { songIds: ids, on }).then(() => toast(t(on ? 'm.faved' : 'm.unfaved')))
    .catch((e) => { console.error('set_favorite', e); toast(String(e)); });
}

// ---------- state ----------
function applyState(st) {
  const prev = ps.id;
  ps = { ...ps, ...st };
  if (ps.id !== prev) onSong(ps.id);
  onPos(ps.pos, !!ps.playing);
  paint();
  for (const fn of listeners) fn(ps);
}

function paint() {
  const s = song(ps.id);
  $('mini').hidden = !ps.id;
  const playIcon = ps.playing ? '#i-pause' : '#i-play';
  $('minipp').querySelector('use').setAttribute('href', playIcon);
  $('nppp').querySelector('use').setAttribute('href', playIcon);
  $('np').classList.toggle('playing', !!ps.playing);
  if (s) {
    if ($('minititle').textContent !== s.t || $('minicv').dataset.id !== s.id) {
      $('minititle').textContent = s.t;
      $('miniartist').textContent = s.a || t('m.unknownArtist');
      $('minicv').outerHTML = cover(s).replace('class="cv', `id="minicv" data-id="${esc(s.id)}" class="cv`);
    }
    $('nptitle').textContent = s.t;
    $('npartist').textContent = [s.a || t('m.unknownArtist'), s.b].filter(Boolean).join(' · ');
  }
  $('npshuf').classList.toggle('on', !!ps.shuffle);
  $('nprep').classList.toggle('on', !ps.shuffle); // one mode at a time: list loop, shuffle or repeat one
  $('nprep').querySelector('use').setAttribute('href', ps.repeat === 'one' ? '#i-rep1' : '#i-rep');
  paintFav();
  showPos(ps.pos);
  paintCover();
}

export function paintFav() {
  const on = !!ps.id && isFav(ps.id);
  $('npfav').classList.toggle('on', on);
  $('npfav').querySelector('use').setAttribute('href', on ? '#i-heartf' : '#i-heart');
}

function showPos(pos) {
  const d = ps.dur || 0;
  const p = d ? Math.min(100, Math.max(0, (pos / d) * 100)) : 0;
  $('miniprog').style.width = p + '%';
  if (dragging) return;
  $('npseek').value = Math.round(p * 10);
  $('npseek').style.setProperty('--p', p + '%');
  $('nppos').textContent = mmss(pos);
  $('npdur').textContent = mmss(d);
}

function seek(secs) {
  if (ps.dur) secs = Math.min(secs, ps.dur);
  holdPosUntil = performance.now() + 600;
  ps.pos = secs;
  showPos(secs);
  seekTo(secs, ps.playing);
  call('player_seek', { secs });
}

// ---------- full-screen page ----------
let npOpen = false;
let shownCover = null;
let colorSeq = 0;
const darkMode = matchMedia('(prefers-color-scheme: dark)');
/** Status bar icons: light over the player page, else following the page colours. */
export function systemBars() {
  if (isMock) return;
  // the record and wine themes' player page is a dark backdrop; the others stay light unless the phone is dark
  const darkPage = npOpen && ['record', 'wine'].includes(document.documentElement.dataset.mtheme);
  api.invoke('android_system_bars', { light: !darkPage && !darkMode.matches }).catch(() => {});
}
export const nowPlayingOpen = () => npOpen;

function paintCover() {
  const s = song(ps.id);
  const key = s ? s.id + ':' + s.pc : '';
  if (key === shownCover) return;
  shownCover = key;
  $('nplabel').className = 'disc-label ' + (s ? cover(s).match(/cv (g\d)/)[1] : 'g6');
  $('nplabel').innerHTML = s ? cover(s).replace(/^<span[^>]*>|<\/span>$/g, '') : '';
  $('npart').innerHTML = s ? cover(s) + '<span class="np-art-rec"><i class="' + $('nplabel').className + '">' + $('nplabel').innerHTML + '</i></span>' : '';
  const seq = ++colorSeq;
  if (!s) return;
  api.invoke('cover_palette', { id: s.id }).catch(() => null).then((p) => {
    if (seq !== colorSeq) return;
    const c = paletteColors(p || { dominant: [150, 82, 44] });
    const st = $('np').style;
    st.setProperty('--np-top', c.top); st.setProperty('--np-mid', c.mid); st.setProperty('--np-bottom', c.bottom);
    st.setProperty('--np-ink', c.ink); st.setProperty('--np-mute', c.mute); st.setProperty('--np-off', c.off);
    st.setProperty('--np-accent', c.accent);
    // the wine theme's mini player takes the cover's colour too (the library page itself does not)
    $('mini').style.setProperty('--mini-tint', c.top);
    $('mini').style.setProperty('--np-accent', c.accent);
  });
}

export function openNowPlaying(lyrics = false) {
  if (!ps.id) return;
  const el = $('np');
  npOpen = true;
  el.hidden = false;
  el.classList.add('away');
  paintCover();
  requestAnimationFrame(() => requestAnimationFrame(() => el.classList.remove('away')));
  systemBars();
  const pager = $('nppager');
  pager.scrollLeft = lyrics ? pager.clientWidth : 0;
  pageChanged();
}

export function closeNowPlaying() {
  if (!npOpen) return;
  npOpen = false;
  const el = $('np');
  el.classList.add('away');
  lyricsShown(false);
  setTimeout(() => { if (!npOpen) el.hidden = true; }, 320);
  systemBars();
}

/** Landscape and car screens: the record and the lyrics sit side by side, so there is no pager. */
const wide = matchMedia('(orientation:landscape) and (min-width:720px)');

function pageChanged() {
  const pager = $('nppager');
  if (wide.matches) {
    $('npkicker').textContent = t('m.nowPlaying');
    $('nplyfind').hidden = false;
    lyricsShown(npOpen);
    return;
  }
  const onLyrics = pager.scrollLeft > pager.clientWidth / 2;
  [...$('npdots').children].forEach((d, i) => d.classList.toggle('on', i === (onLyrics ? 1 : 0)));
  $('npkicker').textContent = t(onLyrics ? 'm.lyrics' : 'm.nowPlaying');
  $('nplyrics').classList.toggle('on', onLyrics);
  $('nplyfind').hidden = !onLyrics; // only on the lyrics page
  lyricsShown(npOpen && onLyrics);
}

// ---------- lyrics on the full-screen page ----------
let lyOn = false, release = null, view = null, shownData = null, raf = 0, recenter = false;
const gate = scrollGate(4000);

function lyricsShown(on) {
  if (on === lyOn) return;
  lyOn = on;
  if (on) { release = holdView(); renderLyrics(); if (view) view.center(false); }
  else {
    if (release) release();
    release = null;
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    view = null; shownData = null;
    $('nply').textContent = '';
  }
}

function frame() {
  raf = 0;
  if (!lyOn || !view) return;
  if (view.tick(nowMs())) recenter = true;
  if (recenter && gate.allowed(performance.now())) { recenter = false; view.center(true); }
  if (isPlaying() && !document.hidden) raf = requestAnimationFrame(frame);
}
const kick = () => { if (lyOn && view && view.timed && !raf && !document.hidden) raf = requestAnimationFrame(frame); };

function renderLyrics() {
  if (!lyOn) return;
  const d = ly.data;
  const box = $('nply'), state = $('nplystate');
  if (!d || d.status !== 'ok' || !d.lines.length) {
    view = null; shownData = null;
    box.textContent = '';
    const kind = !ly.id ? 'noSong' : ly.loading ? 'loading' : !d || d.status === 'retry' ? 'retry' : 'none';
    state.innerHTML = `<span>${esc(t('lyrics.' + kind))}</span>${kind === 'retry' ? `<button type="button" class="btn" id="lyretry">${esc(t('lyrics.retryBtn'))}</button>` : ''}`;
    const b = $('lyretry');
    if (b) b.onclick = () => reload();

    return;
  }
  state.textContent = '';
  if (d === shownData) { kick(); return; }
  shownData = d;
  view = renderLines(box, d, {
    trans: ly.trans,
    onSeek: (line) => {
      const target = seekTarget(line, d.offset || 0);
      if (target == null) return;
      seek((target + 0.5) / 1000);
      gate.clear(); recenter = true; kick();
    },
  });
  view.tick(nowMs());
  view.center(false);
  kick();
}

// ---------- queue sheet ----------
let queueShown = false;
async function showQueue() {
  let q;
  try { q = await api.invoke('player_queue'); } catch (e) { console.error('player_queue', e); return; }
  const row = (id, part, i) => {
    const s = song(id);
    if (!s) return '';
    return `<div class="row qrow" ${part ? `data-part="${part}" data-i="${i}" data-id="${esc(id)}"` : ''}>
      <button type="button" class="row" style="min-height:0;padding:0;flex:1;min-width:0" ${part ? `data-act="jump:${part}:${i}"` : ''}>${cover(s)}<span class="t"><b>${esc(s.t)}</b><span>${esc(s.a || t('m.unknownArtist'))}</span></span></button>
      ${part ? `<button type="button" class="more" data-act="rm:${part}:${i}" aria-label="${esc(t('m.remove'))}">${icon('x')}</button>` : ''}</div>`;
  };
  const now = song(q.now);
  const html = `<div class="sh-title">${esc(t('m.queue'))}</div>
    ${now ? `<div class="grp">${esc(t('m.nowPlaying'))}</div><div class="row on">${cover(now)}<span class="t"><b>${esc(now.t)}</b><span>${esc(now.a || t('m.unknownArtist'))}</span></span></div>` : ''}
    ${q.up.length ? `<div class="grp">${esc(t('m.queueAdded'))}</div>${q.up.map((id, i) => row(id, 'up', i)).join('')}` : ''}
    ${q.ctx.length ? `<div class="grp">${esc(t('m.queueNext'))}</div>${q.ctx.map((id, i) => row(id, 'ctx', i)).join('')}` : ''}
    ${!q.up.length && !q.ctx.length ? `<p class="hint">${esc(t('m.queueEmpty'))}</p>` : ''}`;
  const wasOpen = queueShown;
  const body = wasOpen ? $('sheet').querySelector('.sheet-body') : null;
  const top = body ? body.scrollTop : 0;
  if (wasOpen) $('sheet').querySelector('.sheet-body').innerHTML = html;
  else {
    openSheet(html, (act) => {
      const [kind, part, i] = act.split(':');
      const ids = part === 'up' ? q.up : q.ctx;
      const args = { part, index: +i, id: ids[+i] };
      call(kind === 'jump' ? 'player_queue_jump' : 'player_queue_remove', args);
      return kind === 'rm' ? 'keep' : undefined;
    }, { closed: () => { queueShown = false; } });
    queueShown = true;
  }
  if (body) body.scrollTop = top;
}

// ---------- sleep timer ----------
let sleepAt = 0, sleepTick = 0, browserTimer = 0;
const SLEEP_MINUTES = [15, 30, 45, 60, 90];
function setSleep(min) {
  sleepAt = min ? Date.now() + min * 60000 : 0;
  const ms = min * 60000;
  if (isMock) { clearTimeout(browserTimer); if (ms) browserTimer = setTimeout(() => { if (ps.playing) toggle(); }, ms); }
  else api.invoke('android_sleep_timer', { ms }).catch((e) => console.error('sleep', e));
  paintSleep();
  if (min) toast(t('m.timerSet', { n: min }));
}
function paintSleep() {
  clearTimeout(sleepTick);
  const left = sleepAt - Date.now();
  if (sleepAt && left <= 0) sleepAt = 0;
  $('nptimer').classList.toggle('on', !!sleepAt);
  $('nptimerlbl').textContent = sleepAt ? t('m.timerLeft', { n: Math.ceil(left / 60000) }) : t('m.timer');
  if (sleepAt) sleepTick = setTimeout(paintSleep, Math.min(30000, left + 50));
}
function sleepSheet() {
  const opts = SLEEP_MINUTES.map((m) => `<button type="button" class="sh-item" data-act="${m}">${icon('timer')}<span>${esc(t('m.minutes', { n: m }))}</span></button>`).join('');
  openSheet(`<div class="sh-title">${esc(t('m.timer'))}</div>${opts}${sleepAt ? `<button type="button" class="sh-item danger" data-act="0">${icon('x')}<span>${esc(t('m.timerOff'))}</span></button>` : ''}`,
    (act) => setSleep(+act));
}

/** Swipe down on the page closes it (not inside the lyrics, which scroll). */
function swipeToClose(el) {
  let y0 = null, x0 = 0, dy = 0;
  el.addEventListener('touchstart', (e) => {
    if (e.target.closest('.np-ly-pane, input')) { y0 = null; return; }
    y0 = e.touches[0].clientY; x0 = e.touches[0].clientX; dy = 0;
  }, { passive: true });
  el.addEventListener('touchmove', (e) => {
    if (y0 == null) return;
    dy = e.touches[0].clientY - y0;
    const dx = Math.abs(e.touches[0].clientX - x0);
    if (dx > Math.abs(dy)) { y0 = null; el.style.transform = ''; return; }
    if (dy > 0) { el.style.transition = 'none'; el.style.transform = `translateY(${dy}px)`; }
  }, { passive: true });
  el.addEventListener('touchend', () => {
    if (y0 == null) return;
    el.style.transition = '';
    el.style.transform = '';
    if (dy > 110) closeNowPlaying();
    y0 = null;
  });
}

export function songMenuForNow(menu) {
  $('npmore').onclick = () => { const s = song(ps.id); if (s) menu(s, { fromPlayer: true }); };
}

export function initPlayer(c) {
  ctx = c;
  $('miniopen').onclick = () => openNowPlaying();
  $('minipp').onclick = toggle;
  $('mininext').onclick = () => call('player_next');
  $('miniprev').onclick = () => call('player_prev');
  wide.addEventListener('change', pageChanged);
  $('nppp').onclick = toggle;
  $('npnext').onclick = () => call('player_next');
  $('npprev').onclick = () => call('player_prev');
  $('npshuf').onclick = () => {
    const on = !ps.shuffle;
    localStorage.setItem(PLAY_ALL_SHUF, on ? '1' : '0'); // home "Play all" follows the last pick here
    call('player_set_shuffle', { on });
  };
  $('nprep').onclick = () => {
    // from shuffle, the first tap goes to list loop (the backend turns shuffle off)
    const mode = ps.shuffle ? 'all' : REPEAT_NEXT[ps.repeat] || 'all';
    if (ps.shuffle) localStorage.setItem(PLAY_ALL_SHUF, '0');
    call('player_set_repeat', { mode });
  };
  $('npclose').onclick = closeNowPlaying;
  $('npfav').onclick = () => { if (ps.id) setFav([ps.id], !isFav(ps.id)); };
  $('npqueue').onclick = showQueue;
  // always on the lyrics page: wrong lyrics that loaded by themselves can be replaced right there
  $('nplyfind').onclick = () => openLyricFinder(song(ly.id));
  $('nptimer').onclick = sleepSheet;
  $('nplyrics').onclick = () => {
    const pager = $('nppager');
    pager.scrollTo({ left: pager.scrollLeft > pager.clientWidth / 2 ? 0 : pager.clientWidth, behavior: 'smooth' });
  };
  let st = 0;
  $('nppager').addEventListener('scroll', () => { clearTimeout(st); st = setTimeout(pageChanged, 60); }, { passive: true });
  swipeToClose($('np'));
  const range = $('npseek');
  range.addEventListener('input', () => {
    dragging = true;
    const p = range.value / 10;
    range.style.setProperty('--p', p + '%');
    $('nppos').textContent = mmss((p / 100) * (ps.dur || 0));
  });
  range.addEventListener('change', () => { dragging = false; seek((range.value / 1000) * (ps.dur || 0)); });
  const box = $('nply');
  const manual = () => { gate.touch(performance.now()); recenter = true; setTimeout(kick, 4050); };
  box.addEventListener('touchmove', manual, { passive: true });
  box.addEventListener('wheel', manual, { passive: true });
  subscribe(renderLyrics);
  onClock(kick);
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) { if (raf) cancelAnimationFrame(raf); raf = 0; return; }
    paintSleep();
    api.invoke('player_state').then(applyState).catch(() => {});
    kick();
  });
  darkMode.addEventListener('change', systemBars);

  api.listen('player://state', applyState);
  api.listen('player://pos', ({ pos }) => {
    if (performance.now() < holdPosUntil) return;
    ps.pos = pos;
    onPos(pos, ps.playing);
    showPos(pos);
  });
  api.listen('player://error', ({ id }) => {
    const s = song(id);
    toast(t('player.error', { title: s ? s.t : '' }));
  });
  api.listen('player://queue', () => { if (queueShown) showQueue(); });
  return api.invoke('player_state').then(applyState).catch((e) => console.error('player_state', e));
}

/** Library or playlists changed: titles, covers and the heart may differ. */
export function refreshPlayer() {
  shownCover = null;
  paint();
  if (queueShown) showQueue();
}

export { FAV };
