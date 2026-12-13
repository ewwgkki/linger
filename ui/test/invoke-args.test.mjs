// Every api.invoke('cmd', { ...literal }) in the UI must pass each argument the Rust command requires.
// Tauri rejects a call that leaves out a non-Option argument ("missing required key ..."), which is how
// adding to a playlist broke on Android 0.10.2 (save_songs without `remove`).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, dirname, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');

function walk(dir, ext, out = []) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p, ext, out);
    else if (p.endsWith(ext)) out.push(p);
  }
  return out;
}

/** Splits on commas that are not inside <...> or (...). */
function splitArgs(s) {
  const out = []; let depth = 0; let cur = '';
  for (const ch of s) {
    if (ch === '<' || ch === '(') depth++;
    else if (ch === '>' || ch === ')') depth--;
    if (ch === ',' && depth === 0) { out.push(cur); cur = ''; } else cur += ch;
  }
  if (cur.trim()) out.push(cur);
  return out.map((a) => a.trim()).filter(Boolean);
}

const camel = (n) => n.replace(/^_+/, '').replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase());
const injected = /\b(State|AppHandle|Window|WebviewWindow|Webview)\b/;

/** command name → required (non-Option) argument keys, as the UI must spell them. */
export function rustCommands(files) {
  const cmds = new Map();
  for (const f of files) {
    const src = readFileSync(f, 'utf8');
    const re = /#\[tauri::command[^\]]*\]\s*(?:\/\/\/[^\n]*\s*)*pub\s+(?:async\s+)?fn\s+(\w+)\s*(?:<[^>]*>)?\s*\(([\s\S]*?)\)\s*(?:->|\{)/g;
    for (const m of src.matchAll(re)) {
      const required = [];
      for (const a of splitArgs(m[2])) {
        const i = a.indexOf(':');
        const name = a.slice(0, i).trim().replace(/^mut\s+/, '');
        const type = a.slice(i + 1).trim();
        if (injected.test(type) || type.startsWith('Option<')) continue;
        required.push(camel(name));
      }
      if (!cmds.has(m[1])) cmds.set(m[1], required);
    }
  }
  return cmds;
}

/** Calls whose arguments are a plain object literal: [{ cmd, keys, line }]. Spreads and helpers are skipped. */
export function literalInvokes(src) {
  const out = [];
  for (const m of src.matchAll(/invoke\(\s*'(\w+)'\s*,\s*\{([^{}]*)\}\s*\)/g)) {
    if (m[2].includes('...')) continue;
    const keys = splitArgs(m[2]).map((p) => p.split(':')[0].trim());
    out.push({ cmd: m[1], keys, line: src.slice(0, m.index).split('\n').length });
  }
  return out;
}

test('literalInvokes reads keys, including shorthand', () => {
  assert.deepEqual(literalInvokes("api.invoke('save_songs', { songIds: ids, add: [+act] })"),
    [{ cmd: 'save_songs', keys: ['songIds', 'add'], line: 1 }]);
  assert.deepEqual(literalInvokes("invoke('x', { id, on: f(a, b) })")[0].keys, ['id', 'on']);
});

test('every UI invoke passes the arguments its Rust command requires', () => {
  const cmds = rustCommands(walk(join(root, 'src-tauri', 'src'), '.rs'));
  assert.ok(cmds.has('save_songs'), 'save_songs command found');
  const problems = [];
  for (const f of walk(join(root, 'ui', 'js'), '.js')) {
    for (const call of literalInvokes(readFileSync(f, 'utf8'))) {
      const need = cmds.get(call.cmd);
      if (!need) continue;
      const missing = need.filter((k) => !call.keys.includes(k));
      if (missing.length) problems.push(`${relative(root, f)}:${call.line} ${call.cmd} missing ${missing.join(', ')}`);
    }
  }
  assert.deepEqual(problems, []);
});
