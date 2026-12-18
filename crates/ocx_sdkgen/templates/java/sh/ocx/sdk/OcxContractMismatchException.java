// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/** The contract version of something differs from the one this SDK was generated for. */
public final class OcxContractMismatchException extends OcxException {
    private static final long serialVersionUID = 1L;

    private final String subject;
    private final int expected;
    private final int found;

    OcxContractMismatchException(String subject, @Nullable String command, int expected, int found) {
        super(
                subject + " is at contract version " + found + ", this SDK expects " + expected
                        + "; update ocx or the SDK so the two agree",
                command,
                null);
        this.subject = subject;
        this.expected = expected;
        this.found = found;
    }

    /**
     * What differs, as display text such as <code>report `VersionData`</code>.
     *
     * <p>The wording is for people; no code branches on it.
     *
     * @return the display text of the subject
     */
    public String getSubject() {
        return subject;
    }

    /**
     * The version this SDK was generated for.
     *
     * @return the expected version
     */
    public int getExpected() {
        return expected;
    }

    /**
     * The version the binary reports.
     *
     * @return the found version, or zero when the binary reports none
     */
    public int getFound() {
        return found;
    }
}
