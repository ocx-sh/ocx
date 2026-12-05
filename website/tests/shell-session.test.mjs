// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

// A command a reader types sits in a `<ShellSession>` frame; file content never does. Outside a session a shell
// fence or include fails; inside one a non-shell fence in command position fails. Every fence has a language
// and, unless `text`, a `title=` outside a session. Rule: `.claude/rules/docs-style.md` § Terminal Commands.
// Skipped: generated reference pages and the changelog (their text is not written here), and the git-ignored
// `reference/dependencies.md` (absent in CI).

import assert from 'node:assert/strict';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));
const DOCS = join(HERE, '..', 'src', 'content', 'docs');
const GENERATOR = join(HERE, '..', '..', 'crates', 'ocx_schema', 'src', 'docs');

// Reader floors, just under the real counts: a scan that silently loses pages or sessions must fail.
const MIN_PAGES = 109;
const MIN_SESSIONS = 263;
const MIN_FENCES = 500;

const SHELLS = new Set(['sh', 'shell', 'bash', 'zsh', 'console', 'powershell', 'pwsh', 'fish', 'nu', 'nushell', 'elvish', 'bat', 'cmd']);
const IGNORED_GENERATED = ['changelog.md', 'reference/dependencies.md'];

/** Every `.md`/`.mdx` file under `dir`, as a sorted list of absolute paths. */
function pagesUnder(dir) {
  const out = [];
  for (const name of readdirSync(dir).sort()) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) out.push(...pagesUnder(path));
    else if (/\.mdx?$/.test(name)) out.push(path);
  }
  return out;
}

/** The generator-owned directory and page paths (relative to the docs root), read from the generator source. */
function generatedPages() {
  const sources = readdirSync(GENERATOR)
    .filter((n) => n.endsWith('.rs'))
    .map((n) => readFileSync(join(GENERATOR, n), 'utf8'))
    .join('\n');
  const dirs = [...sources.matchAll(/const (?:OWNED_DIR|COMMAND_DIR): &str = "([^"]+)";/g)].map((m) => m[1]);
  const files = [...sources.matchAll(/"(reference\/[a-z0-9\/-]+\.md)"/g)].map((m) => m[1]);
  return { dirs: [...new Set(dirs)], files: [...new Set(files)] };
}

/** The pages a person writes. */
function handWritten(docsDir) {
  const { dirs, files } = generatedPages();
  return pagesUnder(docsDir).filter((file) => {
    const rel = relative(docsDir, file).split('\\').join('/');
    if (IGNORED_GENERATED.includes(rel) || files.includes(rel)) return false;
    return !dirs.some((d) => rel.startsWith(`${d}/`));
  });
}

/**
 * Fences and includes of one page source, judged by the contract in `docs-style.md` § Terminal Commands:
 * every fence has a language; in a session the command-position children (1st, 3rd, ...) are shell or `text`;
 * outside one a non-`text` fence carries `title=`, and an include is non-shell with `title=`.
 * Returns `{ loose: [{ line, rule, what }], sessions, fences }`. Fences close on their own marker and length
 * only (CommonMark), so a fence inside a fence is not counted.
 */
function findLoose(source) {
  const loose = [];
  let sessions = 0;
  let fences = 0;
  let depth = 0;
  let child = 0;
  let fence = null;
  const judge = (line, kind, info) => {
    fences += 1;
    const lang = info.split(/[\s{]/)[0].toLowerCase();
    const titled = /\btitle=/.test(info);
    const hit = (rule, what) => loose.push({ line, rule, what });
    const position = child;
    if (depth > 0) child += 1;
    if (lang === '') return hit('untagged', `${kind} has no language tag`);
    if (depth > 0) {
      if (position % 2 === 0 && !SHELLS.has(lang) && lang !== 'text')
        hit('file-in-session', `${lang} ${kind} in command position of a <ShellSession>: file content, drop the frame and add title="<file name>"`);
    } else if (kind === 'include') {
      if (SHELLS.has(lang)) hit('unframed', `${lang} include outside a <ShellSession>: wrap it`);
      else if (!titled) hit('untitled', `${lang} include has no title="<file name>"`);
    } else if (lang !== 'text' && !titled) {
      hit(SHELLS.has(lang) ? 'unframed' : 'untitled', `${lang} fence outside a <ShellSession> has no title="<file name>"; wrap a command, title a file`);
    }
  };
  source.split('\n').forEach((text, i) => {
    const m = /^\s*(`{3,}|~{3,})(.*)$/.exec(text);
    if (fence) {
      if (m && m[1][0] === fence.ch && m[1].length >= fence.len && m[2].trim() === '') fence = null;
      return;
    }
    if (m) {
      fence = { ch: m[1][0], len: m[1].length };
      judge(i + 1, 'fence', m[2].trim());
      return;
    }
    if (/^\s*<ShellSession(\s|>|$)/.test(text)) {
      sessions += 1;
      depth += 1;
      child = 0;
    } else if (/^\s*<\/ShellSession>/.test(text)) depth = Math.max(0, depth - 1);
    else {
      // The theme include plugin reads the unescaped paragraph: `<<< @/path{info string}`.
      const inc = /^<<<\s+@\/_scripts\/(\S+?)(?:\{(\S.*)\})?$/.exec(text.trim().replace(/\\/g, ''));
      if (inc) judge(i + 1, 'include', inc[2] ?? '');
    }
  });
  return { loose, sessions, fences };
}

function scan(docsDir = DOCS) {
  const pages = handWritten(docsDir);
  const hits = [];
  let sessions = 0;
  let fences = 0;
  for (const file of pages) {
    const rel = relative(docsDir, file).split('\\').join('/');
    const found = findLoose(readFileSync(file, 'utf8'));
    sessions += found.sessions;
    fences += found.fences;
    for (const h of found.loose) hits.push({ rel, ...h });
  }
  return { hits, pages: pages.length, sessions, fences };
}

test('every fence of a hand-written page is a framed command or a titled file', () => {
  const { hits, pages, sessions, fences } = scan();
  assert.ok(pages >= MIN_PAGES, `scan read ${pages} pages, floor is ${MIN_PAGES}`);
  assert.ok(sessions >= MIN_SESSIONS, `scan saw ${sessions} sessions, floor is ${MIN_SESSIONS}`);
  assert.ok(fences >= MIN_FENCES, `scan saw ${fences} fences, floor is ${MIN_FENCES}`);
  const report = hits.map((h) => `${h.rel}:${h.line}: [${h.rule}] ${h.what}`);
  assert.equal(hits.length, 0, `\n${report.join('\n')}`);
});

const fenced = (info, body = 'ocx pull') => '```' + info + '\n' + body + '\n```\n';
const include = (spec) => `\\<\\<\\< @/_scripts/g/x.sh${spec}\n`;
const session = (...children) => `<ShellSession>\n\n${children.join('\n')}\n</ShellSession>\n`;
const rules = (source) => findLoose(source).loose.map((h) => h.rule);

test('rule 1: a fence without a language fails, tagged passes', () => {
  assert.deepEqual(rules(fenced('')), ['untagged']);
  assert.deepEqual(rules(session(fenced(''))), ['untagged']);
  assert.deepEqual(rules(include('')), ['untagged'], 'include with no braces');
  assert.deepEqual(rules(fenced('text')), []);
});

test('rule 2: command position in a session is shell or text, output position is unchecked', () => {
  assert.deepEqual(rules(session(fenced('toml', 'a = 1'))), ['file-in-session']);
  assert.deepEqual(rules(session(fenced('sh'), fenced('text'), fenced('toml', 'a = 1'))), ['file-in-session'], '3rd child');
  assert.deepEqual(rules(session(include('\\{toml\\}'))), ['file-in-session'], 'include in command position');
  assert.deepEqual(rules(session(fenced('sh'), fenced('toml', 'a = 1'))), [], 'output position');
  assert.deepEqual(rules(session(fenced('text', 'ocx pull'), fenced('json', '{}'))), [], 'text command');
  assert.deepEqual(rules(session(include('\\{sh\\}'), fenced('json', '{}'), fenced('bash'))), []);
  assert.deepEqual(rules(`${session(fenced('sh'))}${session(fenced('toml', 'a = 1'))}`), ['file-in-session'], 'position resets per session');
});

test('rule 3: outside a session a fence other than text needs a title', () => {
  assert.deepEqual(rules(fenced('toml', 'a = 1')), ['untitled']);
  assert.deepEqual(rules(fenced('toml title="org.toml"', 'a = 1')), []);
  assert.deepEqual(rules(fenced('toml {2}', 'a = 1')), ['untitled'], 'meta is not a title');
  assert.deepEqual(rules(fenced('sh')), ['unframed']);
  assert.deepEqual(rules(fenced('sh title="build.sh"')), []);
  assert.deepEqual(rules(`${session(fenced('sh'))}${fenced('bash')}`), ['unframed'], 'closed session');
});

test('rule 4: an include outside a session is non-shell and titled', () => {
  assert.deepEqual(rules(include('\\{toml title="org.toml"\\}')), []);
  assert.deepEqual(rules(include('\\{toml\\}')), ['untitled']);
  assert.deepEqual(rules(include('\\{sh\\}')), ['unframed']);
  assert.deepEqual(rules(include('\\{sh title="a.sh"\\}')), ['unframed'], 'shell include is a command even if titled');
  assert.deepEqual(rules(session(include('\\{sh\\}'))), []);
});

test('fences close on their own marker and length only', () => {
  // A ~~~ fence holding a ``` line is one fence; the sh fence after it is judged on its own.
  assert.deepEqual(rules('~~~text\n```sh\nx\n```\n~~~\n'), []);
  assert.equal(findLoose('````text\n```sh\nx\n```\n````\n```sh\ny\n```\n').loose.map((h) => h.line).join(), '6');
});

test('sessions and fences are counted, indented or not', () => {
  assert.equal(findLoose('<ShellSession title="a">\n\n</ShellSession>\n   <ShellSession>\n\n   </ShellSession>\n').sessions, 2);
  assert.equal(findLoose(`${fenced('text')}${include('\\{toml title="a"\\}')}`).fences, 2);
});
