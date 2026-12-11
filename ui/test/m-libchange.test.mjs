import { test } from 'node:test';
import assert from 'node:assert/strict';
import { libraryChange } from '../js/m/libchange.js';

test('a scan that changed nothing reports nothing', () => {
  assert.deepEqual(libraryChange(['a', 'b', 'c'], ['c', 'a', 'b']), { added: 0, removed: 0 });
});

test('new and vanished songs are counted', () => {
  assert.deepEqual(libraryChange(['a', 'b', 'c'], ['a', 'c', 'd', 'e']), { added: 2, removed: 1 });
});

test('the first scan adds every song', () => {
  assert.deepEqual(libraryChange([], ['a', 'b']), { added: 2, removed: 0 });
});

test('renamed files are neither added nor removed', () => {
  assert.deepEqual(libraryChange(['a', 'b'], ['a', 'b2'], 1), { added: 0, removed: 0 });
  assert.deepEqual(libraryChange(['a', 'b'], ['a', 'b2', 'c'], 1), { added: 1, removed: 0 });
});
