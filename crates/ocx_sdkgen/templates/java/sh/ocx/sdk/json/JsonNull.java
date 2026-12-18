// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

/**
 * The JSON {@code null}.
 */
public enum JsonNull implements JsonValue {
    /** The one {@code null} value. */
    INSTANCE;

    @Override
    public String toString() {
        return "null";
    }
}
