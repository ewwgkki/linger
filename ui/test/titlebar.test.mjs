import { test } from 'node:test';
import assert from 'node:assert/strict';
import { parseRgb, isDarkRgb } from '../js/titlebar.js';

test('parseRgb reads computed colours', () => {
  assert.deepEqual(parseRgb('rgb(243, 233, 217)'), [243, 233, 217]);
  assert.deepEqual(parseRgb('rgba(41, 35, 31, 1)'), [41, 35, 31]);
  assert.equal(parseRgb('transparent'), null);
});

test('isDarkRgb picks white caption buttons only on dark themes', () => {
  assert.equal(isDarkRgb([243, 233, 217]), false); // paper light
  assert.equal(isDarkRgb([41, 35, 31]), true); // paper dark
  assert.equal(isDarkRgb([18, 18, 20]), true); // classic dark
});
