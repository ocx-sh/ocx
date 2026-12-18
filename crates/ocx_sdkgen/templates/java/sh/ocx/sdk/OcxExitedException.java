// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * <code>ocx</code> failed without an error document.
 *
 * <p>The exception keeps the first 2,000 bytes of stderr, cut on a character boundary.
 */
public final class OcxExitedException extends OcxException {
    private static final long serialVersionUID = 1L;

    /** How much of stderr the exception keeps and shows. */
    private static final int STDERR_SHOWN = 2000;

    private final @Nullable Integer status;
    private final byte[] stderr;

    OcxExitedException(@Nullable Integer status, byte[] stderr, String command) {
        super(describe(status, stderr, command), command, null);
        this.status = status;
        this.stderr = java.util.Arrays.copyOf(stderr, cut(stderr));
    }

    /**
     * The exit status of the process.
     *
     * <p>The JVM reports a process that a signal ended as {@code 128} plus the signal number on POSIX, so such a
     * process has a status above 128.
     *
     * @return the status, or null when the exit code does not fit an {@code int}
     */
    public @Nullable Integer getStatus() {
        return status;
    }

    /**
     * The start of what the process wrote to stderr.
     *
     * @return a copy of at most 2,000 bytes
     */
    public byte[] getStderr() {
        return stderr.clone();
    }

    /**
     * Tells whether the status is the temporary-failure exit code.
     *
     * @return true when the status maps to the temporary-failure category in the generated table
     */
    @Override
    public boolean isRetryable() {
        return status != null
                && sh.ocx.sdk.types.ErrorCategory.TEMP_FAIL.equals(sh.ocx.sdk.types.ExitCode.of(status).getCategory());
    }

    private static String describe(@Nullable Integer status, byte[] stderr, String command) {
        StringBuilder text = new StringBuilder("ocx ").append(command);
        if (status == null) {
            text.append(" exited with a status outside the range of an int");
        } else {
            text.append(" exited with status ").append(status);
        }
        int cut = cut(stderr);
        String shown = new String(stderr, 0, cut, java.nio.charset.StandardCharsets.UTF_8).stripTrailing();
        if (shown.isEmpty()) {
            text.append(" and printed no error document or stderr; run it by hand to see why");
        } else if (cut < stderr.length) {
            text.append(" and printed no error document; stderr: ")
                    .append(shown)
                    .append(" (cut, ")
                    .append(stderr.length)
                    .append(" bytes in all)");
        } else {
            text.append(" and printed no error document; stderr: ").append(shown);
        }
        return text.toString();
    }

    /** The length to keep: at most 2,000 bytes, moved back so no UTF-8 sequence is split. */
    private static int cut(byte[] stderr) {
        int end = Math.min(STDERR_SHOWN, stderr.length);
        while (end > 0 && end < stderr.length && (stderr[end] & 0xC0) == 0x80) {
            end--;
        }
        return end;
    }
}
