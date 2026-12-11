// Manual cover search: pure helpers shared by the desktop dialog and the phone sheet.

/** Songs that share `s`'s album (same album and artist tags; none without an album tag), `s` first. */
export function albumMates(songs, s) {
  if (!s || !s.b) return s ? [s] : [];
  return [s, ...songs.filter((x) => x !== s && x.id !== s.id && x.b === s.b && x.a === s.a)];
}

/** Ids a picked cover goes to: the whole album when asked and there is one, else the song alone. */
export const coverTargets = (mates, whole) => (whole ? mates : mates.slice(0, 1)).map((x) => x.id);

/** One result per picture (several songs of one album share it), in the services' own order. */
export function uniqueCovers(hits) {
  const seen = new Set();
  return (hits || []).filter((h) => h && h.url && !seen.has(h.url) && seen.add(h.url));
}

export const coverArgs = (title, artist) => ({ title: title.trim(), artist: artist.trim() });
