// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

import org.jspecify.annotations.Nullable;

/**
 * A JSON array.
 *
 * @param items the elements, copied into an unmodifiable list
 */
public record JsonArray(java.util.List<JsonValue> items) implements JsonValue {
    /**
     * Copies the elements.
     */
    public JsonArray {
        items = java.util.List.copyOf(items);
    }

    /** Resolves one RFC 6901 array token: digits without a leading zero, inside the array. */
    @Nullable JsonValue item(String token) {
        if (token.isEmpty() || token.length() > 9 || (token.length() > 1 && token.charAt(0) == '0')) {
            return null;
        }
        int index = 0;
        for (int i = 0; i < token.length(); i++) {
            char digit = token.charAt(i);
            if (digit < '0' || digit > '9') {
                return null;
            }
            index = index * 10 + (digit - '0');
        }
        return index < items.size() ? items.get(index) : null;
    }

    @Override
    public String toString() {
        return JsonWriter.write(this);
    }
}
