// Shared lyrics view: the line list (karaoke highlight, click to seek) plus the frame loop, auto-scroll
// and tools around it. The main-window drawer and the full-screen page each own one instance; an
// instance does work only between show() and hide(), so only the visible one drives frames. Each frame
// touches only the current line's CSS variables, so long lyrics cost no layout.
import { t, onLanguage } from './i18n.js';
import { icon } from './util.js';
import { ly, subscribe, holdView, reload, nowMs, isPlaying, onClock, setOffset, setTrans } from './lyrics.js';
import { seekTarget, scrollGate } from './lyricsmodel.js';
import { renderLines } from './lyricslines.js';
import { seekPlayer } from './player.js';
import { toast } from './settings.js';
import { openLyricSearch } from './lyricsearch.js';

const MANUAL_SCROLL_MS = 4000;
const OFFSET_STEP = 500;
const offsetText = (ms) => t('lyrics.offset', { v: `${ms > 0 ? '+' : ms < 0 ? '-' : ''}${(Math.abs(ms) / 1000).toFixed(1)}` });
const sourceName = (s) => (['netease', 'lrclib', 'embedded', 'file', 'manual'].includes(s) ? t(`lyrics.src.${s}`) : '');

/**
 * Binds a view to the elements `<prefix>state`, `statemsg`, `stateicon`, `statebtn`, `statesearch`, `lines`, `tools`,
 * `offsetbox`, `offset`, `earlier`, `later`, `trans`, `src` and `search`. `onRender` runs on every
 * store change while shown. `keepTools`: the tools row stays up without lyrics (it holds other buttons
 * too), showing none of the lyrics tools. Returns `{ show, hide, shown }`.
 */
export function createLyricsView(prefix, { onRender, keepTools = false } = {}) {
  const $ = (name) => document.getElementById(prefix + name);
  const box = $('lines');
  let on = false, release = null, view = null;
  /** what the current view was built from */
  let shownData = null, shownTrans = null;
  let raf = 0, gateTimer = 0;
  /** the view should return to the current line as soon as the gate allows */
  let recenter = false;
  let pointerHeld = false;
  const gate = scrollGate(MANUAL_SCROLL_MS);

  const stopFrames = () => {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
  };
  const running = () => on && !document.hidden && !!view && view.timed && isPlaying();

  function frame() {
    raf = 0;
    if (!on || !view) return;
    if (view.tick(nowMs())) recenter = true;
    if (recenter && gate.allowed(performance.now())) {
      recenter = false;
      view.center(true);
    }
    if (running()) raf = requestAnimationFrame(frame);
  }

  /** Schedules a frame; the loop keeps going by itself only while playing. */
  function kick() {
    if (on && !document.hidden && view && view.timed && !raf) raf = requestAnimationFrame(frame);
  }

  function manualScroll() {
    gate.touch(performance.now());
    recenter = true;
    clearTimeout(gateTimer);
    gateTimer = setTimeout(kick, MANUAL_SCROLL_MS + 20); // also returns while paused
  }

  function seekLine(line) {
    const target = seekTarget(line, (ly.data && ly.data.offset) || 0);
    if (target == null) return;
    // half a millisecond past the stamp: the conversion to seconds must not land just before the line
    seekPlayer((target + 0.5) / 1000);
    gate.clear();
    recenter = true;
    kick();
  }

  function showState(kind) {
    const el = $('state');
    el.hidden = !kind;
    if (!kind) return;
    const action = kind === 'none' ? 'lyrics.search' : kind === 'retry' ? 'lyrics.retryBtn' : '';
    el.dataset.kind = kind;
    $('statemsg').textContent = t({ idle: 'lyrics.noSong', loading: 'lyrics.loading', none: 'lyrics.none', retry: 'lyrics.retry' }[kind]);
    $('statebtn').hidden = !action;
    if (action) $('statebtn').textContent = t(action);
    $('statesearch').hidden = kind !== 'retry'; // offline: a manual search or local file still works
    $('statesearch').textContent = t('lyrics.search');
  }

  function clearLines() {
    stopFrames();
    view = null;
    shownData = null;
    box.hidden = true;
    box.textContent = '';
  }

  function render() {
    if (!on) return;
    if (onRender) onRender();
    const d = ly.data;
    const hasLines = !!d && d.status === 'ok' && d.lines.length > 0;
    if (!hasLines) {
      clearLines();
      $('tools').hidden = !keepTools;
      if (keepTools) {
        // the state box has its own search button; only the row's other buttons stay
        $('offsetbox').hidden = true;
        $('trans').hidden = true;
        $('src').textContent = '';
        $('search').hidden = true;
      }
      showState(!ly.id ? 'idle' : ly.loading ? 'loading' : !d || d.status === 'retry' ? 'retry' : 'none');
      return;
    }
    showState(null);
    const hasTrans = d.lines.some((l) => l.trans);
    const trans = hasTrans && ly.trans;
    if (d !== shownData || trans !== shownTrans) {
      stopFrames();
      shownData = d;
      shownTrans = trans;
      box.hidden = false;
      view = renderLines(box, d, { trans, onSeek: seekLine });
      view.tick(nowMs());
      view.center(false);
      recenter = false;
    }
    $('tools').hidden = false;
    $('search').hidden = false;
    $('offsetbox').hidden = !view.timed;
    $('offset').textContent = offsetText(d.offset || 0);
    $('trans').hidden = !hasTrans;
    $('trans').setAttribute('aria-pressed', String(!!ly.trans));
    const src = sourceName(d.source);
    $('src').textContent = src ? t('lyrics.sourceLabel', { name: src }) : '';
    kick();
  }

  $('statebtn').onclick = () => {
    if ($('state').dataset.kind === 'retry') reload();
    else openLyricSearch();
  };
  $('statesearch').onclick = () => openLyricSearch();
  $('earlier').onclick = () => setOffset(OFFSET_STEP);
  $('later').onclick = () => setOffset(-OFFSET_STEP);
  $('trans').onclick = () => setTrans(!ly.trans).catch((e) => {
    console.error('lyrics_set_settings', e);
    toast(t('lyrics.saveError'), { icon: 'x', autoHide: 6000 });
  });
  $('search').onclick = openLyricSearch;
  $('stateicon').innerHTML = icon('lyrics');

  box.addEventListener('wheel', manualScroll, { passive: true });
  box.addEventListener('touchmove', manualScroll, { passive: true });
  box.addEventListener('keydown', (e) => { if (['PageUp', 'PageDown', 'Home', 'End', 'ArrowUp', 'ArrowDown'].includes(e.key)) manualScroll(); });
  // dragging the scrollbar: the press lands on the container itself
  box.addEventListener('pointerdown', (e) => { pointerHeld = e.target === box; });
  window.addEventListener('pointerup', () => { pointerHeld = false; });
  window.addEventListener('pointercancel', () => { pointerHeld = false; });
  box.addEventListener('scroll', () => { if (pointerHeld) manualScroll(); }, { passive: true });
  new ResizeObserver(() => { if (on && view && gate.allowed(performance.now())) view.center(false); }).observe(box);

  subscribe(render);
  onClock(kick);
  document.addEventListener('visibilitychange', () => { if (document.hidden) stopFrames(); else kick(); });

  onLanguage(() => { if (on) render(); });

  return {
    /** Call after the container is visible, so the first centring has its real size. */
    show() {
      if (on) return;
      on = true;
      release = holdView();
      render();
      if (view) view.center(false);
    },
    hide() {
      if (!on) return;
      on = false;
      stopFrames();
      clearTimeout(gateTimer);
      gate.clear();
      recenter = false;
      if (release) release();
      release = null;
      clearLines(); // rebuilt on show, so a hidden view holds no nodes for a long song
    },
    shown: () => on,
  };
}
