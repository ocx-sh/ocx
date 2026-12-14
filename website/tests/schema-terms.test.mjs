// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

// The text a schema golden carries comes from Rust doc comments, and the keys the OCX-written documents carry come
// from Rust field names: neither is a page `glossary.test.mjs` reads. Every `description` and `summary` string of every
// golden, and every `properties` key of the documents OCX writes, must avoid the forms the glossary retired.

import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { matcher } from '@ocx-sh/theme/glossary';
import { maskProse } from '../scripts/prose.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const GOLDENS = join(HERE, '..', '..', 'crates', 'ocx_schema', 'tests', 'golden');
const GLOSSARY = JSON.parse(readFileSync(join(HERE, '..', 'src', 'data', 'glossary.json'), 'utf8'));

// Reader floors, just under the real counts: a scan that silently loses text must fail.
const MIN_GOLDENS = 14;
const MIN_DESCRIPTIONS = 3600;
const MIN_KEYS = 1550;
const MIN_FORMS = 90;

// Documents OCX writes: their keys are ours to name. The others (metadata, config, project, ...) are authored by users,
// so their keys are read by people who chose them, and only their descriptions are held.
const WRITTEN = new Set(['reports', 'errors', 'vendor-manifest', 'execution-record']);

const R11 = 'R11 published metadata key; adr_interface_freeze.md#naming-rule';
const WIRE = 'the 0.6.8 report and vendor-manifest wire stays: phase 3 changes no report key';
const O21 = 'O21 launch-record key, named for the on-disk entrypoints/ directory; a rename is a wire change';
// Explicit exceptions: `document:pointer` -> reason.
const ALLOWED = new Map([
  ['reports:/$defs/Bundle/properties/entrypoints', R11],
  ['vendor-manifest:/$defs/Bundle/properties/entrypoints', R11],
  ...['EnvVars', 'ClosureDepOut', 'SurfaceOut', 'ConflictsOut', 'EnvVarsRoot'].map((d) => [`reports:/$defs/${d}/properties/entrypoints`, WIRE]),
  ...['ClosureDepOut', 'SurfaceOut', 'ConflictsOut'].map((d) => [`vendor-manifest:/$defs/${d}/properties/entrypoints`, WIRE]),
  ['vendor-manifest:/$defs/VendorPackage/properties/entrypoints_dir', O21],
]);

const findAvoid = matcher(GLOSSARY, { match: 'avoid' });
const TERM = new Map(GLOSSARY.map((row) => [row.id, row.term]));

const escape = (key) => key.replaceAll('~', '~0').replaceAll('/', '~1');

/** Every description and summary string, and every property key, of one parsed document, with JSON pointers. */
function collect(node, pointer = '', out = { texts: [], keys: [] }, inProperties = false) {
  if (Array.isArray(node)) {
    node.forEach((item, i) => collect(item, `${pointer}/${i}`, out));
  } else if (node && typeof node === 'object') {
    for (const [key, value] of Object.entries(node)) {
      const at = `${pointer}/${escape(key)}`;
      if (inProperties) out.keys.push({ pointer: at, key });
      else if ((key === 'description' || key === 'summary') && typeof value === 'string') out.texts.push({ pointer: at, text: value });
      collect(value, at, out, !inProperties && key === 'properties');
    }
  }
  return out;
}

const hitsIn = (text) => findAvoid(maskProse(text));

/** Scan one document: `{ hits, descriptions, keys }`. */
function scanDocument(name, json, seen = new Set()) {
  const { texts, keys } = collect(json);
  const hits = [];
  const report = (kind, pointer, text) => {
    if (ALLOWED.has(`${name}:${pointer}`)) {
      seen.add(`${name}:${pointer}`);
      return;
    }
    for (const hit of hitsIn(text)) hits.push({ name, kind, pointer, form: hit.text, use: TERM.get(hit.id) });
  };
  for (const { pointer, text } of texts) report('description', pointer, text);
  const written = WRITTEN.has(name);
  if (written) for (const { pointer, key } of keys) report('key', pointer, key.replaceAll('_', ' '));
  return { hits, descriptions: texts.length, keys: written ? keys.length : 0 };
}

function scanGoldens() {
  const files = readdirSync(GOLDENS).filter((n) => n.endsWith('.json'));
  const total = { hits: [], descriptions: 0, keys: 0, goldens: files.length, seen: new Set() };
  for (const file of files) {
    const result = scanDocument(file.replace(/\.json$/, ''), JSON.parse(readFileSync(join(GOLDENS, file), 'utf8')), total.seen);
    total.hits.push(...result.hits);
    total.descriptions += result.descriptions;
    total.keys += result.keys;
  }
  return total;
}

test('no golden description or OCX-written key uses a form the glossary retired', () => {
  const { hits, descriptions, keys, goldens, seen } = scanGoldens();
  const forms = new Set(GLOSSARY.flatMap((row) => row.avoid ?? [])).size;
  assert.ok(goldens >= MIN_GOLDENS, `scan read ${goldens} goldens, floor is ${MIN_GOLDENS}`);
  assert.ok(descriptions >= MIN_DESCRIPTIONS, `scan read ${descriptions} descriptions, floor is ${MIN_DESCRIPTIONS}`);
  assert.ok(keys >= MIN_KEYS, `scan read ${keys} keys, floor is ${MIN_KEYS}`);
  assert.ok(forms >= MIN_FORMS, `scan read ${forms} avoid forms, floor is ${MIN_FORMS}`);
  const dead = [...ALLOWED.keys()].filter((k) => !seen.has(k));
  assert.deepEqual(dead, [], 'an ALLOWED entry matches no key of the goldens');
  const report = hits.map((h) => `${h.name}:${h.pointer}: ${h.kind} "${h.form}" is retired, use "${h.use}"`);
  assert.equal(hits.length, 0, `\n${report.join('\n')}`);
});

test('a planted description and a planted key are caught, and a clean or allowed one is not', () => {
  const doc = (description, key) => ({ $defs: { X: { description, properties: { [key]: { type: 'string' } } } } });
  assert.equal(scanDocument('reports', doc('The entry point.', 'entry_point')).hits.length, 0);
  const bad = scanDocument('reports', doc('The OCI identifier of the package.', 'entry_point'));
  assert.deepEqual(bad.hits.map((h) => [h.kind, h.pointer, h.form]), [['description', '/$defs/X/description', 'OCI identifier']]);
  const key = scanDocument('errors', doc('Fine.', 'entrypoints'));
  assert.deepEqual(key.hits.map((h) => [h.kind, h.pointer]), [['key', '/$defs/X/properties/entrypoints']]);
  assert.equal(scanDocument('metadata', doc('Fine.', 'entrypoints')).hits.length, 0, 'authored documents hold no key rule');
  assert.equal(scanDocument('reports', { $defs: { Other: { properties: { entrypoints: {} } } } }).hits.length, 1, 'an unlisted pointer is caught');
  const summary = scanDocument('reports', { $defs: { X: { summary: 'The OCI identifier.' } } });
  assert.deepEqual(summary.hits.map((h) => [h.kind, h.pointer]), [['description', '/$defs/X/summary']]);
  assert.equal(scanDocument('reports', { $defs: { Bundle: { properties: { description: { description: 'x' } } } } }).descriptions, 1);
  assert.equal(scanDocument('reports', { $defs: { Other: { properties: { entrypoints: { description: 'ok' } } } } }).hits.length, 1);
});

test('the published entrypoints keys are the allowed ones', () => {
  assert.equal(ALLOWED.size, 11);
  const planted = scanDocument('reports', { $defs: { EnvVars: { properties: { entrypoints: {} } } } });
  assert.equal(planted.hits.length, 0, 'a published pointer passes');
});
