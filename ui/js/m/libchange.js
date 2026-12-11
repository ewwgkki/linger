// Pure helper: what a library scan really changed, so the phone only says "library updated"
// when songs were added or removed.

/**
 * Songs added and removed between two lists of song ids. A renamed file gets a new id, so
 * each of the `renamed` files shows up once as added and once as removed: those are left out.
 */
export function libraryChange(beforeIds, afterIds, renamed = 0) {
  const before = new Set(beforeIds);
  const after = new Set(afterIds);
  let added = 0, removed = 0;
  for (const id of after) if (!before.has(id)) added++;
  for (const id of before) if (!after.has(id)) removed++;
  const r = Math.min(renamed || 0, added, removed);
  return { added: added - r, removed: removed - r };
}
