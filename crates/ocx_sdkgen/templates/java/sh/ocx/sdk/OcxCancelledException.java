// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/** The call was cancelled; the process was interrupted, then killed when it did not exit in the grace time. */
public final class OcxCancelledException extends OcxException {
    private static final long serialVersionUID = 1L;

    OcxCancelledException(@Nullable String command, @Nullable InterruptedException cause) {
        super("the call was cancelled and the ocx process was ended", command, cause);
    }

    /**
     * Builds the exception an interrupted wait throws, for a caller that waits itself, such as a retry
     * pause.
     *
     * <p>The interrupt flag stays untouched; the caller restores it.
     *
     * @param cause the interrupt that ended the wait, or null for a cancel with none
     * @return the exception, with no command
     */
    public static OcxCancelledException of(@Nullable InterruptedException cause) {
        return new OcxCancelledException(null, cause);
    }
}
