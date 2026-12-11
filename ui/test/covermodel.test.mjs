import test from 'node:test';
import assert from 'node:assert/strict';
import { albumMates, coverTargets, uniqueCovers, coverArgs } from '../js/covermodel.js';

const s = (id, a, b) => ({ id, a, b });

test('album mates share album and artist, the song first', () => {
  const lib = [s('1', 'A', 'X'), s('2', 'A', 'X'), s('3', 'B', 'X'), s('4', 'A', 'Y'), s('5', 'A', '')];
  assert.deepEqual(albumMates(lib, lib[1]).map((x) => x.id), ['2', '1']);
  assert.deepEqual(albumMates(lib, lib[4]).map((x) => x.id), ['5']); // no album tag: the song alone
  assert.deepEqual(albumMates(lib, null), []);
});

test('targets: the whole album only when asked', () => {
  const m = [s('2'), s('1')];
  assert.deepEqual(coverTargets(m, true), ['2', '1']);
  assert.deepEqual(coverTargets(m, false), ['2']);
});

test('one result per picture, search words trimmed', () => {
  assert.deepEqual(uniqueCovers([{ url: 'a' }, { url: 'b' }, { url: 'a' }, null, { url: '' }]).map((h) => h.url), ['a', 'b']);
  assert.deepEqual(coverArgs('  晴天 ', ' 周杰伦'), { title: '晴天', artist: '周杰伦' });
});
