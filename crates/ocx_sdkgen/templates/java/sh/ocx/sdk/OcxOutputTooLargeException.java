// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/** The stdout or stderr of a buffered call passed its limit, and the process was killed. */
public final class OcxOutputTooLargeException extends OcxException {
    private static final long serialVersionUID = 1L;

    private final String stream;
    private final long limit;

    OcxOutputTooLargeException(String stream, long limit, String command) {
        super(
                "ocx " + stream + " passed the limit of " + limit + " bytes and the process was killed; raise "
                        + ("stderr".equals(stream) ? "Limits.withMaxStderr" : "Limits.withMaxStdout")
                        + " or narrow the command",
                command,
                null);
        this.stream = stream;
        this.limit = limit;
    }

    /**
     * The stream that passed its limit.
     *
     * @return <code>stdout</code> or <code>stderr</code>
     */
    public String getStream() {
        return stream;
    }

    /**
     * The limit that was passed.
     *
     * @return the limit in bytes
     */
    public long getLimit() {
        return limit;
    }
}
