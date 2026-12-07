// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { restoreBraces, restoreMeta } from './code-braces.mjs';

test('restores both artifacts', () => {
  assert.equal(restoreBraces(`{'{'} on = "x" {'}'}, {'{'}{'}'}`), '{ on = "x" }, {}');
});

test('leaves text without artifacts unchanged', () => {
  const text = `a = { b = 1 }\nc = "{'"`;
  assert.equal(restoreBraces(text), text);
});

test('restoreMeta repairs braces and typographic quotes in a fence meta', () => {
  assert.equal(
    restoreMeta(`title=“org.toml” {'{'}"1":2{'}'} {'{'}4{'}'} ins={'{'}5-6{'}'}`),
    'title="org.toml" {"1":2} {4} ins={5-6}',
  );
  assert.equal(restoreMeta('title=„a” x=“b“'), 'title="a" x="b"');
});

test('restoreMeta leaves a clean meta unchanged and passes an absent one through', () => {
  const meta = 'title="org.toml" {"1":2} ins={5-6}';
  assert.equal(restoreMeta(meta), meta);
  assert.equal(restoreMeta(undefined), undefined);
  assert.equal(restoreMeta(''), '');
});
