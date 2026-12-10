// Pure library queries (no DOM). state: { q, artist, album, quality, root, sort:{col,dir}, shelfSort }.
// artist '' means "unknown artist"; null means no filter.
import { norm, quality } from './util.js';
import { lang } from './i18n.js';

const LAST = '￿';
const cache = new WeakMap();

/** Derived, normalized fields for a song, computed once per song object. */
export function info(s) {
  let x = cache.get(s);
  if (!x) {
    x = {
      q: quality(s),
      key: norm([s.t, s.a, s.b, s.p].join(' ')),
      t: norm(s.t),
      a: s.a ? norm(s.a) : LAST,
      b: s.b ? norm(s.b) : LAST,
    };
    cache.set(s, x);
  }
  return x;
}

function filterSongs(songs, state, withPeople) {
  const q = norm((state.q || '').trim());
  const level = state.pageQ || state.quality;
  return songs.filter((s) => {
    const x = info(s);
    return (!q || x.key.includes(q)) &&
      (!withPeople || state.artist == null || s.a === state.artist) &&
      (!withPeople || state.album == null || s.b === state.album) &&
      (state.root == null || s.r === state.root) &&
      (!level || x.q === level);
  });
}

function sortValue(s, col) {
  const x = info(s);
  switch (col) {
    case 'n': return s.n || 999;
    case 's': return s.s;
    case 'fa': return s.ad || 0;
    case 'br': return x.q === 'lossless' ? 9999 : s.br;
    case 'a': return x.a;
    case 'b': return x.b;
    default: return x.t;
  }
}

/** A new seed for the random sort ('r'): each one gives a different order. */
export const newSeed = () => Math.floor(Math.random() * 0x100000000) >>> 0;

/** Position key of song `id` in the random order for `seed`: same seed, same order (no jumping on repaint). */
export function shuffleKey(id, seed) {
  let h = (seed ^ 0x9e3779b9) >>> 0;
  for (const c of String(id)) h = Math.imul(h ^ c.charCodeAt(0), 0x01000193);
  h ^= h >>> 16; h = Math.imul(h, 0x85ebca6b); h ^= h >>> 13; h = Math.imul(h, 0xc2b2ae35); h ^= h >>> 16;
  return h >>> 0;
}

/** `list` in the random order of `seed`. */
export function shuffled(list, seed) {
  const k = list.map((s) => [s, shuffleKey(s.id, seed)]);
  k.sort((a, b) => a[1] - b[1]);
  return k.map((e) => e[0]);
}

/** Search / artist / album / quality / folder filters, then the web version's sort. */
export function selectSongs(songs, state) {
  const { col, dir, seed } = state.sort || { col: 'a', dir: 1 };
  if (col === 'r') return shuffled(filterSongs(songs, state, true), seed || 0);
  const list = filterSongs(songs, state, true).map((s) => ({ s, v: sortValue(s, col) }));
  list.sort(({ s: x, v: a }, { s: y, v: b }) => {
    if (a < b) return -dir;
    if (a > b) return dir;
    if (x.a !== y.a) return x.a < y.a ? -1 : 1;
    if (x.b !== y.b) return x.b < y.b ? -1 : 1;
    return (x.n || 0) - (y.n || 0) || (x.t < y.t ? -1 : x.t > y.t ? 1 : 0);
  });
  return list.map((e) => e.s);
}

/** Artist or album groups: [{ name, songs }]. Unknown artist is name ''; songs without album are left out. */
export function groupShelf(songs, kind, state) {
  const q = norm((state.q || '').trim());
  const groups = new Map();
  for (const s of filterSongs(songs, { ...state, q: '' }, false)) {
    const k = kind === 'artists' ? s.a || '' : s.b;
    if (kind === 'albums' && !k) continue;
    let g = groups.get(k);
    if (!g) groups.set(k, (g = { name: k, songs: [] }));
    g.songs.push(s);
  }
  const list = [...groups.values()].filter((g) => !q || norm(g.name).includes(q) || g.songs.some((s) => info(s).key.includes(q)));
  const byName = (a, b) => a.name.localeCompare(b.name, lang());
  list.sort(state.shelfSort === 'name' ? byName : (a, b) => b.songs.length - a.songs.length || byName(a, b));
  return list;
}
