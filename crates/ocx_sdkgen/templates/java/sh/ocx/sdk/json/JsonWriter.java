// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

/** The compact writer behind every {@code toString} of the six kinds. */
final class JsonWriter {
    private static final String HEX = "0123456789abcdef";

    private JsonWriter() {
    }

    /** Writes {@code value} without whitespace, members in stored order. */
    static String write(JsonValue value) {
        StringBuilder out = new StringBuilder();
        append(out, value);
        return out.toString();
    }

    private static void append(StringBuilder out, JsonValue value) {
        if (value instanceof JsonObject object) {
            out.append('{');
            boolean first = true;
            for (java.util.Map.Entry<String, JsonValue> member : object.members().entrySet()) {
                if (!first) {
                    out.append(',');
                }
                first = false;
                quote(out, member.getKey());
                out.append(':');
                append(out, member.getValue());
            }
            out.append('}');
        } else if (value instanceof JsonArray array) {
            out.append('[');
            boolean first = true;
            for (JsonValue item : array.items()) {
                if (!first) {
                    out.append(',');
                }
                first = false;
                append(out, item);
            }
            out.append(']');
        } else if (value instanceof JsonString string) {
            quote(out, string.value());
        } else if (value instanceof JsonNumber number) {
            out.append(number.lexeme());
        } else if (value instanceof JsonBoolean bool) {
            out.append(bool.value());
        } else {
            out.append("null");
        }
    }

    /** Escapes as serde_json does: the two delimiters, five short forms, other controls as lowercase hex. */
    private static void quote(StringBuilder out, String text) {
        out.append('"');
        for (int i = 0; i < text.length(); i++) {
            char current = text.charAt(i);
            switch (current) {
                case '"' -> out.append("\\\"");
                case '\\' -> out.append("\\\\");
                case '\b' -> out.append("\\b");
                case '\f' -> out.append("\\f");
                case '\n' -> out.append("\\n");
                case '\r' -> out.append("\\r");
                case '\t' -> out.append("\\t");
                default -> {
                    if (current < 0x20) {
                        out.append('\\').append('u').append("00")
                                .append(HEX.charAt(current >> 4)).append(HEX.charAt(current & 0xF));
                    } else {
                        out.append(current);
                    }
                }
            }
        }
        out.append('"');
    }
}
