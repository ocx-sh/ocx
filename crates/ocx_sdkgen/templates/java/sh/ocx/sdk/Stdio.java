// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * Where a stream call sends the child's output, and where it reads the child's input.
 *
 * <p>Immutable. The two sinks are required, the source is optional; pass
 * {@code java.io.OutputStream.nullOutputStream()} to discard a stream. The SDK never closes a stream of the caller,
 * and only its pump threads touch one. Two limits hold. A lone JSON object on stdout, finished or not, with only
 * whitespace after it, is held back until the child exits, a further non-whitespace byte arrives, or 64 KiB are
 * held, so a request-and-response tool stalls. A background process that keeps the inherited stdout or stderr fails
 * the call after the tool exits; redirect its output. For the stdin limit see {@link #withStdin(java.io.InputStream)}.
 */
public final class Stdio {
    private final java.io.OutputStream stdout;
    private final java.io.OutputStream stderr;
    private final java.io.@Nullable InputStream stdin;

    /**
     * Sends the child's stdout and stderr to the given sinks; the child reads end of file on stdin at once.
     *
     * @param stdout receives every byte the child writes to stdout, except an error document of
     *     <code>ocx</code>
     * @param stderr receives every byte the child writes to stderr
     */
    public Stdio(java.io.OutputStream stdout, java.io.OutputStream stderr) {
        this(stdout, stderr, null);
    }

    private Stdio(java.io.OutputStream stdout, java.io.OutputStream stderr, java.io.@Nullable InputStream stdin) {
        this.stdout = stdout;
        this.stderr = stderr;
        this.stdin = stdin;
    }

    /**
     * Returns a copy that feeds the child's stdin from <code>stdin</code> up to its end of file.
     *
     * <p>A <code>read</code> in progress when the call ends may finish later, its bytes are discarded, and
     * its thread lives until that <code>read</code> returns. Close or end a stdin that never reaches end of
     * file.
     *
     * @param stdin the source of the child's input
     * @return a copy of this object with the source set
     */
    public Stdio withStdin(java.io.InputStream stdin) {
        return new Stdio(stdout, stderr, stdin);
    }

    /** The sink of the child's stdout. */
    java.io.OutputStream stdout() {
        return stdout;
    }

    /** The sink of the child's stderr. */
    java.io.OutputStream stderr() {
        return stderr;
    }

    /** The source of the child's stdin, or null when the child reads end of file at once. */
    java.io.@Nullable InputStream stdin() {
        return stdin;
    }
}
