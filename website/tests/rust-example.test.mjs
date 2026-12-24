// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

// The program on the Rust page is the file its `sdk-example` link names, at that release tag of ocx-sdk-rust,
// where a test runs it. The link is the only place that holds the tag. Needs the network, so this file is not in
// the `test` script of package.json; `website:check` runs it on every pull request.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const PAGE = join(HERE, '..', 'src', 'content', 'docs', 'integration', 'rust.mdx');
const LINK = /^\[sdk-example\]: https:\/\/github\.com\/(ocx-sh\/ocx-sdk-rust)\/blob\/(v\d+\.\d+\.\d+)\/(examples\/\w+\.rs)$/m;

/** The text at `url`; three tries, because one dropped connection must not fail a pull request. */
async function fetchText(url) {
  for (let attempt = 1; ; attempt += 1) {
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(10_000) });
      assert.equal(response.status, 200, url);
      return await response.text();
    } catch (error) {
      if (attempt === 3) throw error;
    }
  }
}

test('the Rust page shows the released example unchanged', async () => {
  const page = readFileSync(PAGE, 'utf8');
  const link = page.match(LINK);
  assert.ok(link, 'the `sdk-example` link names a file at a release tag of ocx-sdk-rust');
  const [, repo, tag, file] = link;
  const programs = [...page.matchAll(/^```rust [^\n]*\n(.*?)^```$/gms)].map((m) => m[1]);
  assert.equal(programs.length, 1, 'one Rust program on the page');

  const source = await fetchText(`https://raw.githubusercontent.com/${repo}/${tag}/${file}`);
  // The first line is the key that binds the file to its page in the SDK repository.
  assert.equal(programs[0], source.replace(/^\/\/ doc: \S+\n/, ''), `the program differs from ${file} at ${tag}`);
  assert.ok(page.includes(`\`ocx-sdk\` ${tag.slice(1)}`), `the page names version ${tag.slice(1)}`);
});
