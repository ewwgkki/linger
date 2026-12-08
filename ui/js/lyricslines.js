// Lyric lines: renders a lyrics result into a scroll box and paints the karaoke highlight.
// Shared by the desktop lyrics views and the phone player. Only DOM, no app state.
import { esc } from './util.js';
import { lineIndex, wordFill, lineFill } from './lyricsmodel.js';

const calm = () => matchMedia('(prefers-reduced-motion:reduce)').matches;

function lineHtml(line, i, showTrans) {
  const timed = line.start != null;
  const blank = !line.text.trim();
  const words = line.words || [];
  const text = blank ? '♪'
    : words.length ? words.map((w) => `<span class="ly-w">${esc(w.text)}</span>`).join('')
    : esc(line.text);
  const tr = showTrans && line.trans ? `<span class="ly-tr">${esc(line.trans)}</span>` : '';
  const cls = `ly-line${words.length ? ' has-w' : ''}${blank ? ' blank' : ''}`;
  const inner = `<span class="ly-text">${text}</span>${tr}`;
  return timed
    ? `<button type="button" class="${cls}" data-i="${i}" tabindex="-1">${inner}</button>`
    : `<p class="${cls} plain">${inner}</p>`;
}

/**
 * Renders `data.lines` into the scroll container `el`. opts: `trans` (show translations),
 * `onSeek(line, i)` (a timed line was activated). Returns the view:
 * `tick(ms)` paints the highlight and returns true when the current line changed;
 * `center(smooth)` scrolls the current line to the middle.
 */
export function renderLines(el, data, opts = {}) {
  const lines = data.lines || [];
  const timed = data.kind !== 'plain' && lines.length > 0 && lines[0].start != null;
  el.classList.add('ly-scroll');
  el.innerHTML = `<div class="ly-list${timed ? '' : ' is-plain'}">${lines.map((l, i) => lineHtml(l, i, !!opts.trans)).join('')}</div>`;
  const nodes = [...el.querySelectorAll('.ly-line')];
  let cur = -1, wordEls = [], textEl = null, last = [];

  const setFill = (node, k, v) => {
    const f = Math.round(v * 1000) / 1000;
    if (last[k] === f) return;
    last[k] = f;
    node.style.setProperty('--fill', f);
  };
  const setCurrent = (i) => {
    const old = nodes[cur];
    if (old) { old.classList.remove('cur'); old.tabIndex = -1; old.removeAttribute('aria-current'); }
    cur = i;
    last = [];
    const node = nodes[i];
    wordEls = node ? [...node.querySelectorAll('.ly-w')] : [];
    textEl = node ? node.querySelector('.ly-text') : null;
    if (node) { node.classList.add('cur'); node.tabIndex = 0; node.setAttribute('aria-current', 'true'); }
    else if (nodes[0] && timed) nodes[0].tabIndex = 0; // keeps the list reachable by keyboard before the first line
  };

  el.onclick = (e) => {
    const b = timed && e.target.closest('.ly-line[data-i]');
    if (b && opts.onSeek) opts.onSeek(lines[+b.dataset.i], +b.dataset.i);
  };
  el.onkeydown = (e) => {
    if (!timed || (e.key !== 'ArrowDown' && e.key !== 'ArrowUp')) return;
    const b = e.target.closest('.ly-line[data-i]');
    const next = b && nodes[+b.dataset.i + (e.key === 'ArrowDown' ? 1 : -1)];
    if (next) { e.preventDefault(); next.focus(); }
  };
  if (timed) setCurrent(-1);

  return {
    timed,
    tick(ms) {
      if (!timed) return false;
      const i = lineIndex(lines, ms);
      const changed = i !== cur;
      if (changed) setCurrent(i);
      if (cur < 0) return changed;
      const line = lines[cur];
      if (wordEls.length) line.words.forEach((w, k) => setFill(wordEls[k], k, wordFill(w, ms)));
      else if (textEl) setFill(textEl, 0, lineFill(lines, cur, ms));
      return changed;
    },
    center(smooth) {
      const node = nodes[cur] || (timed ? nodes[0] : null);
      if (!node) return;
      const top = node.offsetTop + node.offsetHeight / 2 - el.clientHeight / 2;
      el.scrollTo({ top: Math.max(0, top), behavior: smooth && !calm() ? 'smooth' : 'auto' });
    },
  };
}
