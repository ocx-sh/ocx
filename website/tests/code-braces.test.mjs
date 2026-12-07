// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

// A file pulled in with `<<<` must reach the page as written: the engine's literal-brace rewrite
// (`{'{'}`, `{'}'}`) must not stay visible in a code block, nor may a block title carry typographic quotes
// (the fence meta of an include is read as paragraph text). Reads the text of every built page.

import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const DIST_DOCS = join(dirname(fileURLToPath(import.meta.url)), '..', 'dist', 'docs');
const REQUIRE_DIST = process.env.WEBSITE_REQUIRE_DIST === '1';
// Reader floor, just under the real count: a scan that loses pages must fail.
const MIN_PAGES = 100;

const ARTIFACT = /\{'[{}]'\}/;

/** Text of `html`: tags stripped, the entities the renderer writes decoded. */
function textOf(html) {
  return html
    .replace(/<(script|style)[\s\S]*?<\/\1>/g, '')
    .replace(/<[^>]*>/g, '')
    .replace(/&#x([0-9a-f]+);/gi, (_, h) => String.fromCodePoint(parseInt(h, 16)))
    .replace(/&#(\d+);/g, (_, d) => String.fromCodePoint(Number(d)))
    .replace(/&quot;/g, '"')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&amp;/g, '&');
}

/** Every `index.html` under `dir`. */
function htmlPages(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? htmlPages(join(dir, e.name)) : e.name === 'index.html' ? [join(dir, e.name)] : [],
  );
}

test('no built page shows the literal-brace rewrite in its text', { skip: !existsSync(DIST_DOCS) && !REQUIRE_DIST && 'no built dist/docs' }, () => {
  assert.ok(existsSync(DIST_DOCS), 'dist/docs missing: run `task website:build`');
  const pages = htmlPages(DIST_DOCS);
  assert.ok(pages.length >= MIN_PAGES, `read only ${pages.length} pages`);
  const bad = pages.filter((p) => ARTIFACT.test(textOf(readFileSync(p, 'utf8')))).map((p) => relative(DIST_DOCS, dirname(p)));
  assert.deepEqual(bad, []);
});

const TITLE = /<span class="title">([^<]*)<\/span>/g;
const TYPOGRAPHIC_QUOTE = /^[\u201c\u201d\u201e]|[\u201c\u201d\u201e]$/;

test('no built code-block title starts or ends with a typographic quote', { skip: !existsSync(DIST_DOCS) && !REQUIRE_DIST && 'no built dist/docs' }, () => {
  assert.ok(existsSync(DIST_DOCS), 'dist/docs missing: run `task website:build`');
  const pages = htmlPages(DIST_DOCS);
  assert.ok(pages.length >= MIN_PAGES, `read only ${pages.length} pages`);
  const bad = pages
    .filter((p) => [...readFileSync(p, 'utf8').matchAll(TITLE)].some((m) => TYPOGRAPHIC_QUOTE.test(textOf(m[1] ?? ''))))
    .map((p) => relative(DIST_DOCS, dirname(p)));
  assert.deepEqual(bad, []);
});
