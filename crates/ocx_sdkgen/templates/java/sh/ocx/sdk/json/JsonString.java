// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

/**
 * A JSON string.
 *
 * @param value the text; a lone surrogate is refused, because it would not survive the UTF-8 round trip
 */
public record JsonString(String value) implements JsonValue {
    /**
     * Refuses a value holding a lone surrogate.
     */
    public JsonString {
        requireWellFormed(value);
    }

    /** Throws when {@code text} holds a surrogate without its pair. */
    static void requireWellFormed(String text) {
        int i = 0;
        while (i < text.length()) {
            char current = text.charAt(i);
            if (Character.isHighSurrogate(current) && i + 1 < text.length()
                    && Character.isLowSurrogate(text.charAt(i + 1))) {
                i += 2;
            } else if (Character.isSurrogate(current)) {
                throw new JsonException("a string holds a lone surrogate at index " + i);
            } else {
                i++;
            }
        }
    }

    @Override
    public String toString() {
        return JsonWriter.write(this);
    }
}
