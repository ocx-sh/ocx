// Offline check of the budgets and page discovery: `node --test scripts/`.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { ocxRedirects } from '../plugins/redirects.mjs';
import { BUDGET, CATEGORIES, HTML_GZ_MAX, assertions, budgetOf, classOf, oversizedHtml, pages, pathOf } from '../lighthouse.budgets.mjs';

// ocx-sh/website tests/budgets.mjs `content` class: ceilings, never exceeded here.
const WEBSITE = { preJsGz: 11 * 1024, totalBytes: 147 * 1024, domElements: 900 };

test('budgets stay at or under the website ceilings', () => {
  for (const k of Object.keys(WEBSITE)) assert.ok(BUDGET[k] <= WEBSITE[k], k);
});

test('classOf: guides are their own class, every other route is content', () => {
  assert.equal(classOf('/guides/x/'), 'guide');
  assert.equal(classOf('/explanation/x/'), 'content');
  assert.equal(classOf('/'), 'content');
});

test('budgetOf: guide differs from content in the DOM limit only', () => {
  assert.deepEqual(budgetOf('/guides/x/'), { ...BUDGET, domElements: 2400 });
  assert.deepEqual(budgetOf('/reference/x/'), BUDGET);
  assert.equal(assertions(budgetOf('/guides/x/'))['dom-size'][1].maxNumericValue, 2400);
  assert.equal(assertions(budgetOf('/reference/x/'))['dom-size'][1].maxNumericValue, 900);
});

test('assertions: 100 per category, budgets, median run', () => {
  const a = assertions();
  for (const c of CATEGORIES) assert.equal(a[`categories:${c}`][1].minScore, 1);
  assert.equal(a['dom-size'][1].maxNumericValue, BUDGET.domElements);
  assert.ok(Object.values(a).every(([lvl, o]) => lvl === 'error' && o.aggregationMethod === 'median-run'));
});

test('pages: routes from dist HTML, sorted, base-prefixed, the theme fragments left out', () => {
  const d = mkdtempSync(join(tmpdir(), 'lh-'));
  mkdirSync(join(d, 'guides/x'), { recursive: true });
  mkdirSync(join(d, 'frag/sidebar/_all'), { recursive: true });
  for (const f of ['index.html', '404.html', 'guides/x/index.html', 'frag/sidebar/_all/index.html'])
    writeFileSync(join(d, f), '<html></html>');
  writeFileSync(join(d, 'a.js'), '');
  const routes = pages(d);
  assert.deepEqual(routes, ['/', '/404.html', '/guides/x/']);
  assert.equal(pathOf('/guides/x/'), '/docs/guides/x/');
  assert.deepEqual(oversizedHtml(d + '/', routes), []);
  assert.throws(() => pages(join(d, 'nope')), /missing dist/);
});


test('lighthouse: an oversized page fails on its bytes before Chrome starts', () => {
  const d = mkdtempSync(join(tmpdir(), 'lh-big-'));
  mkdirSync(join(d, 'big'), { recursive: true });
  writeFileSync(join(d, 'index.html'), '<html></html>');
  writeFileSync(join(d, 'big/index.html'), `<html><body>${randomBytes(HTML_GZ_MAX).toString('hex')}`);
  const r = spawnSync(process.execPath, ['scripts/lighthouse.mjs', '--page', '/big/'], {
    cwd: fileURLToPath(new URL('..', import.meta.url)),
    env: { ...process.env, LH_DIST: d, CHROME_PATH: '/nonexistent', LH_PORT: '4399' },
    encoding: 'utf8',
    timeout: 60_000,
  });
  const out = `${r.stdout}${r.stderr}`;
  assert.equal(r.status, 1, out);
  assert.match(out, new RegExp(`/big/: \\d+ B gzip > ${HTML_GZ_MAX}`));
  assert.ok(!out.includes('Running Lighthouse'), out);
});

// Lighthouse follows a stub to its destination, so the stub URL would only re-audit another page.
test('pages: redirect stubs are skipped, a page that only gained a fragment map stays', async () => {
  const d = mkdtempSync(join(tmpdir(), 'lh-'));
  mkdirSync(join(d, 'guides/x'), { recursive: true });
  writeFileSync(join(d, 'index.html'), '<html></html>');
  writeFileSync(join(d, 'guides/x/index.html'), '<html><head></head></html>');
  const redirects = mkdtempSync(join(tmpdir(), 'lh-redirects-'));
  writeFileSync(
    join(redirects, 't.json'),
    JSON.stringify({
      '/docs/old/': { to: '/docs/guides/x/' },
      '/docs/guides/x/': { fragments: { a: '/docs/guides/x/#b' } },
    }),
  );
  const plugin = ocxRedirects({ dir: redirects });
  plugin.hooks['astro:config:setup']();
  await plugin.hooks['astro:build:done']({ dir: pathToFileURL(`${d}/`) });
  assert.ok(existsSync(join(d, 'old/index.html')), 'the plugin wrote the stub');
  assert.deepEqual(pages(d), ['/', '/guides/x/']);
});
