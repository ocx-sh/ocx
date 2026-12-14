// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

// The stability policy page is the one `stability.md` of the repository. It carries the three patterns the
// surface-evolution check (ARGS-EVO-10) counts, the anchors other pages link, a sidebar entry and an
// inventory row.

import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, '..', '..');
const SKIP = new Set(['node_modules', '.git', 'target', 'dist']);

/** Every file named `stability.md` under `dir`. */
function stabilityPages(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    if (SKIP.has(entry.name)) return [];
    const path = join(dir, entry.name);
    if (entry.isDirectory()) return stabilityPages(path);
    return entry.name === 'stability.md' ? [path] : [];
  });
}

test('the only stability.md carries the three ARGS-EVO-10 patterns and the anchors', () => {
  const pages = stabilityPages(ROOT);
  assert.deepEqual(pages, [join(ROOT, 'website', 'src', 'content', 'docs', 'stability.md')]);
  const text = readFileSync(pages[0], 'utf8');
  for (const pattern of [/breaking.*(major|minor)/i, /deprecat.*minor/i, /(before|pre-) ?1\.0/i]) {
    assert.match(text, pattern);
  }
  for (const anchor of ['release-line', 'interfaces', 'not-an-interface', 'levels', 'deprecation', 'breaking-changes']) {
    assert.ok(text.includes(`{#${anchor}}`), `anchor ${anchor}`);
  }
  assert.match(text, /exit-codes\.md/);
  assert.doesNotMatch(text, /\b88\b/);
  assert.match(text, /reference\/command-line\/index\.md#stability-levels/);
  assert.match(text, /tombstones? stay until 1\.0/i);
});

test('the sidebar and the page inventory list the page', () => {
  const config = readFileSync(join(ROOT, 'website', 'astro.config.mjs'), 'utf8');
  assert.ok(config.includes("'/stability/'"));
  const ia = readFileSync(join(ROOT, '.claude', 'artifacts', 'docs_ia.md'), 'utf8');
  assert.match(ia, /^\| — \| stability\.md \| explanation \| — \| misc \| project \|$/m);
});

test('the roadmap marks stable CLI semver shipped', () => {
  const roadmap = readFileSync(join(ROOT, 'website', 'src', 'content', 'docs', 'roadmap.md'), 'utf8');
  assert.match(roadmap, /^\| Stable CLI semver \| Shipped \| \[Stability\]\[stability\] \|$/m);
});

test('the glossary has one stability-level row and never an experimental variant', () => {
  const rows = JSON.parse(readFileSync(join(ROOT, 'website', 'src', 'data', 'glossary.json'), 'utf8'));
  const matching = rows.filter((row) => row.id === 'stability-level');
  assert.equal(matching.length, 1);
  assert.equal(matching[0].category, 'interface');
  assert.equal(matching[0].learnMore, 'stability/#levels');
  assert.deepEqual(matching[0].variants, ['stability level', 'stability levels']);
  for (const row of rows) {
    assert.ok(!row.variants.some((variant) => variant.toLowerCase() === 'experimental'), `${row.id} lists experimental`);
  }
});
