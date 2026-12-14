import { test } from 'node:test';
import assert from 'node:assert/strict';
import { libraryIds, songIndex, spareCount, dupGroups } from '../js/dups.js';

const lib = {
  songs: [{ id: 'a', t: 'x' }, { id: 'c', t: 'y' }, { id: 'd', t: 'y' }],
  hidden: [{ id: 'h', t: 'z' }],
  copies: [{ id: 'b', t: 'x' }, { id: 'b2', t: 'x' }, { id: 'h2', t: 'z' }],
  dups: [{ k: 'x', ids: ['a', 'b', 'b2'], pick: true, split: false }, { k: 'y', ids: ['c', 'd'], pick: false, split: true }],
};

test('library ids cover shown and spare copies', () => {
  assert.deepEqual(libraryIds(lib).sort(), ['a', 'b', 'b2', 'c', 'd', 'h2']);
  assert.deepEqual(libraryIds({}), []);
});

test('a spare copy resolves to the copy shown in its place', () => {
  const m = songIndex(lib);
  assert.equal(m.get('b').id, 'a');
  assert.equal(m.get('b2').id, 'a');
  assert.equal(m.get('d').id, 'd');
  assert.equal(m.get('h').id, 'h');
  assert.equal(m.get('h2').id, 'h2');
});

test('spares are counted only for merged groups', () => {
  assert.equal(spareCount(lib), 2);
  assert.equal(spareCount({}), 0);
});

test('groups list merged ones first, with their songs', () => {
  const g = dupGroups({ ...lib, dups: [lib.dups[1], lib.dups[0]] });
  assert.deepEqual(g.map((x) => [x.k, x.split, x.songs.map((s) => s.id)]), [['x', false, ['a', 'b', 'b2']], ['y', true, ['c', 'd']]]);
});
