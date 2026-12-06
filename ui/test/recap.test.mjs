import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { setMessages } from '../js/i18n.js';
import { recapModel, durationText, windows } from '../js/views/recap.js';

const load = (l) => JSON.parse(readFileSync(new URL(`../i18n/${l}.json`, import.meta.url), 'utf8'));

test('no plays means the empty hint', () => {
  assert.equal(recapModel({ songs: [], artists: [], albums: [], year_plays: 0, year_secs: 0, year_top: null }).empty, true);
  assert.equal(recapModel(null).empty, true);
  assert.equal(recapModel({ songs: [{ id: 'a', title: 'x', artist: '', plays: 1 }], year_plays: 1, year_secs: 100 }).empty, false);
});

test('listening time reads in hours and minutes', () => {
  setMessages('zh-CN', load('zh-CN'));
  assert.equal(durationText(0), '0 分钟');
  assert.equal(durationText(45 * 60), '45 分钟');
  assert.equal(durationText(3 * 3600), '3 小时');
  assert.equal(durationText(3 * 3600 + 20 * 60 + 10), '3 小时 20 分钟');
  setMessages('en', load('en'));
  assert.equal(durationText(90 * 60), '1 hr 30 min');
});

test('the recap windows are 30 days back and January 1, local time', () => {
  const now = new Date(2026, 11, 5, 18, 30);
  const w = windows(now);
  assert.equal(w.recent, Math.floor(now.getTime() / 1000) - 30 * 86400);
  assert.equal(w.year, Math.floor(new Date(2026, 0, 1).getTime() / 1000));
});
