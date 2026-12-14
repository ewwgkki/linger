// Pure helpers for duplicate songs (the same song in several files), shared by desktop and phone.
// The backend shows one copy of each merged song in `songs` and sends the spare copies in `copies`.

/** Ids of every song file the library knows, shown or spare (scan changes are counted on these). */
export function libraryIds(lib) {
  return [...(lib.songs || []), ...(lib.copies || [])].map((s) => s.id);
}

/**
 * Lookup by id: shown and hidden songs as themselves, a spare copy as the copy that is shown in
 * its place (so playlists, favorites and stats that name a spare still find the song).
 */
export function songIndex(lib) {
  const byId = new Map([...(lib.songs || []), ...(lib.hidden || [])].map((s) => [s.id, s]));
  const spare = new Map((lib.copies || []).map((s) => [s.id, s]));
  for (const g of lib.dups || []) {
    if (g.split) continue;
    const shown = byId.get(g.ids[0]);
    if (shown) for (const id of g.ids.slice(1)) if (!byId.has(id)) byId.set(id, shown);
  }
  // spares of hidden songs (not in any listed group) still resolve to themselves
  for (const [id, s] of spare) if (!byId.has(id)) byId.set(id, s);
  return byId;
}

/** Spare copies left out of the library list. */
export function spareCount(lib) {
  return (lib.dups || []).reduce((n, g) => n + (g.split ? 0 : g.ids.length - 1), 0);
}

/** Groups to list in settings: merged ones first, then the ones shown apart; each with its song rows. */
export function dupGroups(lib) {
  const all = new Map([...(lib.songs || []), ...(lib.copies || [])].map((s) => [s.id, s]));
  const out = (lib.dups || []).map((g) => ({ k: g.k, split: !!g.split, pick: !!g.pick, songs: g.ids.map((id) => all.get(id)).filter(Boolean) }))
    .filter((g) => g.songs.length > 1);
  return [...out.filter((g) => !g.split), ...out.filter((g) => g.split)];
}
