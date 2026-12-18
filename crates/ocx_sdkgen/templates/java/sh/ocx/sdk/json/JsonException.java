// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

import org.jspecify.annotations.Nullable;

/**
 * The input is not JSON, or not the shape a type expects; the message names the JSON pointer.
 */
public final class JsonException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    /**
     * Creates the exception.
     *
     * @param message what is wrong and where
     */
    public JsonException(String message) {
        super(message);
    }

    /**
     * Creates the exception with a cause.
     *
     * @param message what is wrong and where
     * @param cause the failure underneath, if any
     */
    public JsonException(String message, @Nullable Throwable cause) {
        super(message, cause);
    }
}
