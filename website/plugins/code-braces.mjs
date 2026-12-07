// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

// shortcut: undoes the theme's brace escaping in included code and in its fence meta, drop it when `@ocx-sh/theme` inserts code includes without that escape.
// The theme inserts an include as raw Markdown with the engine's literal-brace rewrite, which leaves `{'{'}` and `{'}'}` as visible text in a code block
// and turns the braces of a line marker (`{4}`) in the meta into text Expressive Code ignores. Typographic quotes in the meta are smartypants output.

/** `value` with the rewrite undone: `{'{'}` back to `{`, `{'}'}` back to `}`. */
export function restoreBraces(value) {
  return value.replaceAll("{'{'}", '{').replaceAll("{'}'}", '}');
}

/** `meta` with the braces restored and typographic double quotes turned back to `"`; `undefined` stays. */
export function restoreMeta(meta) {
  return meta === undefined ? meta : restoreBraces(meta).replace(/[\u201c\u201d\u201e]/g, '"');
}

/** Astro integration: adds the mdast plugin that restores braces in every code block and its meta. */
export function ocxCodeBraces() {
  return {
    name: 'ocx-code-braces',
    hooks: {
      'astro:config:setup': ({ config }) => {
        config.markdown.processor.options.mdastPlugins.push({
          name: 'ocx-code-braces',
          code(node, ctx) {
            const value = restoreBraces(node.value);
            if (value !== node.value) ctx.setProperty(node, 'value', value);
            const meta = restoreMeta(node.meta ?? undefined);
            if (meta !== node.meta && meta !== undefined) ctx.setProperty(node, 'meta', meta);
          },
        });
      },
    },
  };
}
