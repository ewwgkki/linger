import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { setMessages } from '../js/i18n.js';
import { countsText, restoredText, visible, whenText, SHOWN } from '../js/backups.js';

const load = (l) => JSON.parse(readFileSync(new URL(`../i18n/${l}.json`, import.meta.url), 'utf8'));
const zh = load('zh-CN'), en = load('en');

test('backup counts read naturally in both languages', () => {
  setMessages('zh-CN', zh);
  assert.equal(countsText(3, 120), '3 个歌单 · 120 首收藏');
  setMessages('en', en);
  assert.equal(countsText(1, 1), '1 playlist · 1 liked song');
  assert.equal(countsText(2, 0), '2 playlists · 0 liked songs');
});

test('restore message mentions songs that are not in the library', () => {
  setMessages('zh-CN', zh);
  assert.equal(restoredText({ playlists: 2, favorites: 5, relinked: 3, missing: 0 }), '已恢复 2 个歌单 · 5 首收藏。');
  assert.equal(restoredText({ playlists: 2, favorites: 5, relinked: 0, missing: 4 }),
    '已恢复 2 个歌单 · 5 首收藏。 其中 4 首歌暂时不在曲库中，仍保留在歌单里，找到后即可播放。');
  setMessages('en', en);
  assert.match(restoredText({ playlists: 1, favorites: 1, relinked: 0, missing: 1 }), /^Restored 1 playlist · 1 liked song\. 1 song isn't/);
});

test('only the newest backups show until asked for all', () => {
  const list = Array.from({ length: 8 }, (_, i) => ({ file: String(i) }));
  assert.equal(visible(list, false).length, SHOWN);
  assert.equal(visible(list, false)[0].file, '0');
  assert.equal(visible(list, true).length, 8);
  assert.equal(visible(list.slice(0, 2), false).length, 2);
});

test('backup time is shown as a local date', () => {
  const s = whenText(1796512851, 'en');
  assert.match(s, /2026/);
});

test('every backup error the backend sends has words', () => {
  const src = readFileSync(new URL('../../src-tauri/src/backup.rs', import.meta.url), 'utf8');
  const keys = [...src.matchAll(/"(backup\.[a-zA-Z]+)"/g)].map((m) => m[1]);
  assert.ok(keys.length >= 4);
  for (const k of keys) {
    assert.ok(k in zh, `zh-CN ${k}`);
    assert.ok(k in en, `en ${k}`);
  }
});

test('crossfade choices read as seconds, with Off for zero', async () => {
  const { crossfadeLabel, CROSSFADE } = await import('../js/settings.js');
  setMessages('zh-CN', zh);
  assert.deepEqual(CROSSFADE.map(crossfadeLabel), ['关闭', '2 秒', '4 秒', '6 秒', '8 秒', '10 秒', '12 秒']);
});
