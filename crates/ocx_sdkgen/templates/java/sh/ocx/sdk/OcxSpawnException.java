// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * The process could not be started or waited on, its output stayed open after it exited, or a stream of
 * the caller failed.
 */
public final class OcxSpawnException extends OcxException {
    private static final long serialVersionUID = 1L;

    OcxSpawnException(String reason, @Nullable String command, @Nullable Throwable cause) {
        super("cannot run ocx: " + reason, command, cause);
    }
}
