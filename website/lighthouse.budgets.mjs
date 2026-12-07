// Lighthouse budgets and page discovery for `pnpm run lighthouse` (scripts/lighthouse.mjs).
// Two classes. `content` values come from the class of that name in ocx-sh/website tests/budgets.mjs and never go above it.
// `guide` is docs-only, for long task pages under /guides/: DOM limit 2,400 by owner decision, every other value as `content`.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';

const KB = 1024;

/** Served under this path on ocx.sh (astro.config.mjs `base`). */
export const BASE = '/docs/';

/** Bytes, gzip of the response body, except `domElements`. */
export const BUDGET = { preJsGz: 11 * KB, totalBytes: 147 * KB, domElements: 900 };

/** The class of a route: pages under /guides/ are `guide`, everything else `content`. */
export const classOf = (route) => (route.startsWith('/guides/') ? 'guide' : 'content');

const BUDGETS = { content: BUDGET, guide: { ...BUDGET, domElements: 2400 } };

/** The budget a route is held to. */
export const budgetOf = (route) => BUDGETS[classOf(route)];

/** Gzipped HTML must fit two simulated round trips (30 TCP segments, 43.8 KB on the wire): one costs ~1355 ms LCP, two ~1505 ms,
 * both score 100 (theme 0.4.0, measured to 31.6 KB); a third is unmeasured and predicted at ~1655 ms, no margin. */
export const HTML_GZ_MAX = 43_400;

export const CATEGORIES = ['performance', 'accessibility', 'best-practices', 'seo'];

/** lhci assertions: 100 in every category plus the budgets, judged on the median run. */
export function assertions(budget = BUDGET) {
  const opt = (o) => ['error', { aggregationMethod: 'median-run', ...o }];
  return {
    ...Object.fromEntries(CATEGORIES.map((c) => [`categories:${c}`, opt({ minScore: 1 })])),
    'resource-summary:script:size': opt({ maxNumericValue: budget.preJsGz }),
    'total-byte-weight': opt({ maxNumericValue: budget.totalBytes }),
    'dom-size': opt({ maxNumericValue: budget.domElements }),
  };
}

/** The script plugins/redirects.mjs gives a stub, and only a stub, a `data-to` target on. */
const STUB = /<script id="ocx-fragment-map"[^>]* data-to="/;

/**
 * Every built HTML page as a sorted route (`x/index.html` -> `/x/`, `404.html` as itself), redirect stubs
 * and the theme's `frag/` documents left out. Lighthouse follows a stub and would audit its destination under the stub's name.
 */
export function pages(distDir) {
  if (!existsSync(distDir)) throw new Error(`missing dist: ${distDir}`);
  return readdirSync(distDir, { recursive: true, encoding: 'utf8' })
    .map((f) => f.split('\\').join('/'))
    // frag/: the theme's deferred parts (sidebar groups), bare noindex documents fetched by a page, never visited.
    .filter((f) => f.endsWith('.html') && !f.startsWith('frag/') && !STUB.test(readFileSync(join(distDir, f), 'utf8')))
    .map((f) => (f === 'index.html' ? '/' : `/${f.replace(/index\.html$/, '')}`))
    .sort();
}

/** Route -> served path under BASE. */
export const pathOf = (route) => BASE + route.slice(1);

/** Pages whose gzipped HTML is over HTML_GZ_MAX, as `route: bytes` strings. */
export function oversizedHtml(distDir, routes = pages(distDir)) {
  return routes.flatMap((r) => {
    const file = r.endsWith('/') ? `${r}index.html` : r;
    const n = gzipSync(readFileSync(distDir + file)).length;
    return n > HTML_GZ_MAX ? [`${r}: ${n} B gzip > ${HTML_GZ_MAX}`] : [];
  });
}
