import { test } from 'node:test';
import assert from 'node:assert/strict';
import { initial, initials, letterOf, matches } from '../js/m/search.js';

test('Chinese characters give their pinyin initial', () => {
  assert.equal(initial('周'), 'z');
  assert.equal(initial('杰'), 'j');
  assert.equal(initial('伦'), 'l');
  assert.equal(initial('阿'), 'a');
  assert.equal(initial('爱'), 'a');
  assert.equal(initial('八'), 'b');
  assert.equal(initial('在'), 'z');
  assert.equal(initial('一'), 'y');
});

test('initials of a mixed name', () => {
  assert.equal(initials('周杰伦'), 'zjl');
  assert.equal(initials('晴天'), 'qt');
  assert.equal(initials('Hello World'), 'hw');
  assert.equal(initials('G.E.M. 邓紫棋'), 'gemdzq');
});

test('index letter for the A-Z bar', () => {
  assert.equal(letterOf('apple'), 'A');
  assert.equal(letterOf('Ölstrom'), 'O');
  assert.equal(letterOf('稻香'), 'D');
  assert.equal(letterOf('  七里香'), 'Q');
  assert.equal(letterOf('1999'), '#');
  assert.equal(letterOf(''), '#');
});

test('search matches text and pinyin initials', () => {
  const s = { t: '七里香', a: '周杰伦', b: '七里香' };
  assert.ok(matches(s, '七里'));
  assert.ok(matches(s, 'zjl'));
  assert.ok(matches(s, 'qlx'));
  assert.ok(matches(s, 'ZJL'));
  assert.ok(!matches(s, 'xyz'));
  const e = { t: 'Autumn Letters', a: 'Mira Lane', b: null };
  assert.ok(matches(e, 'mira'));
  assert.ok(matches(e, 'autumn let'));
  assert.ok(!matches(e, 'zjl'));
});
