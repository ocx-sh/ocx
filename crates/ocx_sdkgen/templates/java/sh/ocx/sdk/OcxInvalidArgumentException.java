// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/** An argument was refused before the process started. */
public final class OcxInvalidArgumentException extends OcxException {
    private static final long serialVersionUID = 1L;

    private final String arg;
    private final String reason;

    OcxInvalidArgumentException(String arg, String reason) {
        super("argument `" + arg + "` refused before ocx ran: " + reason, null, null);
        this.arg = arg;
        this.reason = reason;
    }

    /**
     * The argument that was refused.
     *
     * @return the name of the flag, positional or operand
     */
    public String getArg() {
        return arg;
    }

    /**
     * Why the argument was refused.
     *
     * @return the reason, as text for people
     */
    public String getReason() {
        return reason;
    }
}
