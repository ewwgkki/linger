import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { setMessages } from '../js/i18n.js';
import { summary, resultText, stemOf, withTyped } from '../js/rename.js';

const load = (l) => JSON.parse(readFileSync(new URL(`../i18n/${l}.json`, import.meta.url), 'utf8'));

test('the preview counts what changes and what stays', () => {
  assert.deepEqual(summary([{ skip: null }, { skip: 'rename.same' }, { skip: null }]), { ready: 2, kept: 1 });
  assert.deepEqual(summary([]), { ready: 0, kept: 0 });
});

test('results say how many were renamed and how many failed', () => {
  setMessages('zh-CN', load('zh-CN'));
  assert.equal(resultText({ renamed: 3, failed: [] }), '已改名 3 首。');
  assert.match(resultText({ renamed: 2, failed: [{}] }), /^已改名 2 首。 1 首没有改成/);
  setMessages('en', load('en'));
  assert.equal(resultText({ renamed: 1, failed: [] }, true), 'Undone: 1 song has its old name back.');
});

test('every reason the backend gives has words', () => {
  const src = readFileSync(new URL('../../src-tauri/src/rename.rs', import.meta.url), 'utf8');
  const keys = [...src.matchAll(/"(rename\.[a-zA-Z]+)"/g)].map((m) => m[1]);
  assert.ok(keys.length >= 7);
  for (const l of ['zh-CN', 'en']) for (const k of keys) assert.ok(k in load(l), `${l} ${k}`);
});

test('a typed name is kept without its extension, and dropping it brings the suggestion back', () => {
  assert.equal(stemOf('She - Elvis Costello.mp3', 'mp3'), 'She - Elvis Costello');
  assert.equal(stemOf('Song.MP3', 'mp3'), 'Song');
  assert.equal(stemOf('noext', ''), 'noext');
  let typed = withTyped({}, 'a', '  She - Elvis Costello ', 'x - y');
  assert.deepEqual(typed, { a: 'She - Elvis Costello' });
  assert.deepEqual(withTyped(typed, 'b', 'x - y', 'x - y'), typed, 'the suggestion itself is not a typed name');
  assert.deepEqual(withTyped(typed, 'a', '', null), {});
});
