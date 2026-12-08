// Phone search and the A-Z index: plain text match plus pinyin initials ("zjl" finds Zhou Jielun written in Chinese).
// Initials come from the pinyin collation built into the browser (Android WebView has it), so no
// dictionary ships with Linger. No DOM here.
import { norm } from '../util.js';

const collator = new Intl.Collator('zh-Hans-CN-u-co-pinyin');
// first character of each initial in pinyin order (there are no syllables starting with i, u, v)
const BOUNDS = '\u963f\u516b\u5693\u54d2\u59b8\u53d1\u65ee\u54c8\u8ba5\u5494\u5783\u5988\u62cf\u5662\u5991\u4e03\u5465\u4ee8\u4ed6\u7a75\u5915\u4e2b\u5e00';
const LETTERS = 'abcdefghjklmnopqrstwxyz';
const han = (c) => /[\u3400-\u9fff\uf900-\ufaff]/.test(c);

/** Lowercase initial of one character: a Latin letter itself, a Chinese character's pinyin initial, else ''. */
export function initial(c) {
  if (!c) return '';
  const plain = c.normalize('NFD')[0].toLowerCase();
  if (plain >= 'a' && plain <= 'z') return plain;
  if (!han(c) || collator.compare(c, BOUNDS[0]) < 0) return '';
  let k = 0;
  for (let i = 1; i < BOUNDS.length; i++) if (collator.compare(c, BOUNDS[i]) >= 0) k = i;
  return LETTERS[k];
}

/** Initials of a name: Chinese characters one by one, other words by their first letter. */
export function initials(text) {
  let out = '';
  let inWord = false;
  for (const c of String(text || '')) {
    if (han(c)) { out += initial(c); inWord = false; continue; }
    const isAlnum = /[\p{L}\p{N}]/u.test(c);
    if (isAlnum && !inWord) out += initial(c);
    inWord = isAlnum && !/[.]/.test(c);
  }
  return out;
}

/** Letter for the A-Z bar: 'A'..'Z', or '#' for digits, symbols and empty names. */
export function letterOf(text) {
  const c = String(text || '').trim()[0];
  const i = initial(c);
  return i ? i.toUpperCase() : '#';
}

const cache = new WeakMap();
function keys(s) {
  let k = cache.get(s);
  if (!k) {
    k = { text: norm([s.t, s.a, s.b].filter(Boolean).join(' ')), ini: [s.t, s.a, s.b].filter(Boolean).map(initials) };
    cache.set(s, k);
  }
  return k;
}

/** True when song-like `s` ({ t, a, b }) matches the query: its words, or the pinyin initials of a name. */
export function matches(s, query) {
  const q = norm(query).trim();
  if (!q) return true;
  const k = keys(s);
  if (k.text.includes(q)) return true;
  return /^[a-z]+$/.test(q) && k.ini.some((x) => x.includes(q));
}
