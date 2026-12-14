// Lets `node --test ui/test/` work on Node versions that resolve a directory argument as a module.
for (const f of ['util', 'library', 'vlist', 'i18n', 'playlists', 'selection', 'savepicker', 'reorder', 'importview', 'filters', 'songinfo', 'lyrics', 'skin', 'update', 'backups', 'recap', 'rename', 'm-search', 'm-libchange', 'covermodel', 'dups', 'invoke-args']) import(`./${f}.test.mjs`);
