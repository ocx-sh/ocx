// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

import org.jspecify.annotations.Nullable;

/**
 * A JSON value as {@code ocx} printed it. The six kinds are closed by RFC 8259, so the type is sealed.
 */
public sealed interface JsonValue permits JsonObject, JsonArray, JsonString, JsonNumber, JsonBoolean, JsonNull {
    /**
     * Looks a value up by RFC 6901 pointer.
     *
     * @param pointer the pointer; the empty pointer addresses this value
     * @return the value at the pointer, or {@code null} when nothing is there or the pointer is malformed
     */
    default @Nullable JsonValue at(String pointer) {
        if (pointer.isEmpty()) {
            return this;
        }
        if (pointer.charAt(0) != '/') {
            return null;
        }
        @Nullable JsonValue current = this;
        for (String token : pointer.substring(1).split("/", -1)) {
            String key = token.replace("~1", "/").replace("~0", "~");
            if (current instanceof JsonObject object) {
                current = object.get(key);
            } else if (current instanceof JsonArray array) {
                current = array.item(key);
            } else {
                return null;
            }
        }
        return current;
    }

    /**
     * Compact JSON text, as {@code Json.writeUtf8} writes it. Strings and structure match serde_json's compact
     * form byte for byte; a number is its stored lexeme, which serde_json may rewrite.
     *
     * @return the compact JSON text
     */
    @Override
    String toString();
}
