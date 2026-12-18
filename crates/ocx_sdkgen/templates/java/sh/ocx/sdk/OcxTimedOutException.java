// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/** The call ran past its timeout; the process was interrupted, then killed when it did not exit in time. */
public final class OcxTimedOutException extends OcxException {
    private static final long serialVersionUID = 1L;

    private final java.time.Duration timeout;

    OcxTimedOutException(java.time.Duration timeout, String command) {
        super(
                "ocx " + command + " did not finish within " + timeout
                        + " and was ended; raise Limits.withTimeout or find out why it is slow",
                command,
                null);
        this.timeout = timeout;
    }

    /**
     * The deadline that passed.
     *
     * @return the timeout of the call
     */
    public java.time.Duration getTimeout() {
        return timeout;
    }
}
