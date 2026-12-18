// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

/**
 * The JSON values of the {@code ocx} wire and the reader and writer that move them.
 *
 * <p>This package reads {@code ocx} output. It is not a general-purpose JSON library. The reader is strict: it
 * accepts at most 127 nested containers and a number lexeme of at most 1,000 characters, and it refuses a
 * duplicate key, a byte order mark, invalid UTF-8 and a lone surrogate. A number keeps its lexeme, so a value of
 * any range survives a round trip.
 */
@org.jspecify.annotations.NullMarked
package sh.ocx.sdk.json;
