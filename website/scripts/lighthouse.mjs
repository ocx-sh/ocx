#!/usr/bin/env node
// `pnpm run lighthouse [--page /reference/environment/ ...]`: serve dist/docs under /docs/ with a
// small gzip static server (what the CDN does), run lhci (mobile preset) on each page and assert 100 in all four
// categories plus lighthouse.budgets.mjs. Needs `task website:build` first; a page over the HTML byte
// ceiling fails first, without Chrome. No --page = every built page. LH_LANES (default 3) parallel lanes;
// a failing page gets 3 more runs, one at a time, judged on the median. Chrome: CHROME_PATH, CHROME_BIN, Playwright.
// Lanes after ocx-sh/website scripts/lighthouse.mjs, without its cache and memory clamp.
import { spawn } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, normalize, sep } from 'node:path';
import { gzipSync } from 'node:zlib';
import { fileURLToPath } from 'node:url';
import { BASE, CATEGORIES, assertions, budgetOf, oversizedHtml, pages, pathOf } from '../lighthouse.budgets.mjs';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const DIST = process.env.LH_DIST || `${ROOT}dist/docs`;
const OUT = `${ROOT}.lighthouseci`;
const PORT = process.env.LH_PORT || '4322';
const LANES = Math.max(1, Number(process.env.LH_LANES) || 3);
const argv = process.argv.slice(2);
const wanted = argv.flatMap((a, i) => (argv[i - 1] === '--page' ? [a] : []));

const NO_WSL = { NODE_OPTIONS: `${process.env.NODE_OPTIONS ?? ''} --require ${ROOT}scripts/no-wsl.cjs` };
// Async, so the static server below keeps answering while lhci runs. Output is buffered so parallel
// lanes do not interleave; `audit` prints it when the page fails.
const run = (cmd, args, cwd, env = {}) =>
  new Promise((done) => {
    const child = spawn(cmd, args, { cwd, env: { ...process.env, ...env } });
    let log = '';
    child.stdout.on('data', (d) => { log += d; });
    child.stderr.on('data', (d) => { log += d; });
    child.on('exit', (code) => done({ ok: code === 0, log }));
    child.on('error', (e) => done({ ok: false, log: `${log}${e}\n` }));
  });

async function chromePath() {
  const fromEnv = process.env.CHROME_PATH || process.env.CHROME_BIN;
  if (fromEnv) return fromEnv;
  return (await import('playwright-core')).chromium.executablePath();
}

async function waitFor(url) {
  for (let i = 0; i < 60; i++) {
    if (await fetch(url).then((r) => r.ok, () => false)) return;
    await new Promise((r) => setTimeout(r, 500));
  }
  throw new Error(`preview did not come up at ${url}`);
}

/** One line of category scores and the budgeted numbers from the last collected run. */
function summary(out) {
  const file = readdirSync(out).filter((f) => /^lhr-.*\.json$/.test(f)).sort().pop();
  if (!file) return 'no report';
  const lhr = JSON.parse(readFileSync(`${out}/${file}`, 'utf8'));
  const scores = CATEGORIES.map((c) => Math.round(lhr.categories[c].score * 100)).join('/');
  const dom = lhr.audits['dom-size'].numericValue;
  const bytes = Math.round(lhr.audits['total-byte-weight'].numericValue / 1024);
  const lcp = lhr.audits['largest-contentful-paint']?.numericValue;
  const html = lhr.audits['network-requests']?.details?.items?.[0]?.transferSize;
  return `${scores} dom=${dom} bytes=${bytes}KiB lcp=${lcp === undefined ? '?' : Math.round(lcp)}ms html=${html ?? '?'}B`;
}

/** lhci collect + assert for one URL in its own directory (lhci writes `.lighthouseci` under its cwd). */
async function audit(route, runs, chrome) {
  const url = `http://localhost:${PORT}${pathOf(route)}`;
  const dir = `${OUT}/${new URL(url).pathname.replace(/[^a-z0-9]+/gi, '_')}${runs}`;
  mkdirSync(dir, { recursive: true });
  const rc = `${dir}/rc.json`;
  writeFileSync(rc, JSON.stringify({
    ci: {
      collect: { url: [url], numberOfRuns: runs, chromePath: chrome,
        settings: { chromeFlags: '--headless=new --no-sandbox', disableFullPageScreenshot: true } },
      assert: { assertions: assertions(budgetOf(route)) },
    },
  }));
  const lhci = (cmd) => run('pnpm', ['exec', 'lhci', cmd, `--config=${rc}`], dir, NO_WSL);
  const collect = await lhci('collect');
  const assert = collect.ok ? await lhci('assert') : { ok: false, log: '' };
  const ok = assert.ok;
  if (!ok) process.stdout.write(collect.log + assert.log);
  console.log(`${ok ? 'PASS' : 'FAIL'} ${url} ${summary(`${dir}/.lighthouseci`)}`);
  return ok;
}

const routes = wanted.length ? wanted : pages(DIST);
const big = oversizedHtml(DIST, routes);
if (big.length) {
  console.error(`HTML over Lighthouse's second simulated round trip (~1655 ms LCP with no margin, shows up as performance 99):\n${big.join('\n')}`);
  process.exit(1);
}
const chrome = await chromePath();
const bad = [];
rmSync(OUT, { recursive: true, force: true });
console.log(`${routes.length} pages under ${BASE} on ${LANES} lane(s)`);
const TYPES = { '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript', '.json': 'application/json',
  '.svg': 'image/svg+xml', '.woff2': 'font/woff2', '.xml': 'application/xml' };
const server = createServer((req, res) => {
  const send = (f) => {
    const body = readFileSync(f);
    const type = TYPES[extname(f)] ?? 'application/octet-stream';
    const text = /^(text|application\/(json|xml))|svg/.test(type);
    res.writeHead(200, { 'content-type': type, ...(text ? { 'content-encoding': 'gzip' } : {}) });
    res.end(text ? gzipSync(body) : body);
  };
  let path;
  try {
    path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  } catch {
    res.writeHead(400).end();
    return;
  }
  const file = normalize(join(DIST, path.slice(BASE.length - 1)));
  try {
    if (!path.startsWith(BASE) || !(file === DIST || file.startsWith(DIST + sep))) throw new Error('outside');
    send(path.endsWith('/') ? join(file, 'index.html') : file);
  } catch {
    res.writeHead(404).end();
  }
}).listen(Number(PORT), '127.0.0.1');
try {
  await waitFor(`http://localhost:${PORT}${BASE}`);
  const queue = [...routes];
  const failed = [];
  const lane = async () => {
    for (let r; (r = queue.shift()) !== undefined; ) if (!(await audit(r, 1, chrome))) failed.push(r);
  };
  await Promise.all(Array.from({ length: Math.min(LANES, routes.length) }, lane));
  for (const r of failed) if (!(await audit(r, 3, chrome))) bad.push(`${r}: Lighthouse failed`);
} finally {
  server.close();
  server.closeAllConnections();
}
if (bad.length) { console.error(`\nFAILED:\n${bad.join('\n')}`); process.exit(1); }
console.log('Lighthouse: all pages green');
