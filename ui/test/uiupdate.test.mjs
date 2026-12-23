// What every interface must keep, or installed copies would refuse or drop an interface update.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { versionText } from '../js/uiupdate.js';

const read = (f) => readFileSync(join(dirname(fileURLToPath(import.meta.url)), '..', f), 'utf8');

test('both interfaces report that they started', () => {
  // without this call the app takes the interface for broken and goes back to the previous one
  for (const f of ['js/app.js', 'js/m/app.js']) assert.match(read(f), /^\s+reportReady\(\);$/m, f);
});

test('the pages have no inline scripts', () => {
  // an updated interface has no script hashes, so its security policy blocks inline ones
  for (const f of ['index.html', 'mobile.html']) {
    for (const [, attrs, body] of read(f).matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/g)) {
      assert.match(attrs, /\bsrc=/, f);
      assert.equal(body.trim(), '', f);
    }
    assert.doesNotMatch(read(f), /<style\b/, f);
  }
});

test('the version text names an interface update only when there is one', () => {
  const t = (k, v) => `${k} ${v.version} ${v.rev ?? ''}`.trim();
  assert.equal(versionText(t, '1.2.3', { rev: 0 }), 'update.version 1.2.3');
  assert.equal(versionText(t, '1.2.3', { rev: 4 }), 'update.versionUi 1.2.3 4');
});
