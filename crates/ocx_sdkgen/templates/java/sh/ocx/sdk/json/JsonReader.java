// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

/**
 * A strict recursive-descent reader over UTF-8 bytes. It refuses a byte order mark, invalid UTF-8, a lone
 * surrogate, a raw control character, a duplicate key, nesting past 127 containers, a number lexeme past 1,000
 * characters and anything after the value but whitespace.
 */
final class JsonReader {
    private static final int MAX_DEPTH = 127;
    private static final int MAX_LEXEME = 1_000;

    private final byte[] input;
    private final StringBuilder pointer = new StringBuilder();
    private final java.nio.charset.CharsetDecoder decoder = java.nio.charset.StandardCharsets.UTF_8.newDecoder()
            .onMalformedInput(java.nio.charset.CodingErrorAction.REPORT)
            .onUnmappableCharacter(java.nio.charset.CodingErrorAction.REPORT);
    private int position;
    private int depth;

    private JsonReader(byte[] input) {
        this.input = input;
    }

    /** Reads one document; the whole input must be consumed. */
    static JsonValue read(byte[] utf8) {
        JsonReader reader = new JsonReader(utf8);
        if (utf8.length >= 3 && (utf8[0] & 0xFF) == 0xEF && (utf8[1] & 0xFF) == 0xBB && (utf8[2] & 0xFF) == 0xBF) {
            throw reader.fail("a byte order mark is not allowed");
        }
        reader.skipWhitespace();
        JsonValue value = reader.value();
        reader.skipWhitespace();
        if (reader.position != utf8.length) {
            throw reader.fail("unexpected content after the value");
        }
        return value;
    }

    private JsonException fail(String reason) {
        return new JsonException(describe(reason));
    }

    private JsonException fail(String reason, Throwable cause) {
        return new JsonException(describe(reason), cause);
    }

    private String describe(String reason) {
        return reason + " at byte " + position + (pointer.length() == 0 ? "" : " (" + pointer + ")");
    }

    private int peek() {
        return position < input.length ? input[position] & 0xFF : -1;
    }

    private void skipWhitespace() {
        while (position < input.length) {
            int next = input[position];
            if (next != ' ' && next != '\t' && next != '\n' && next != '\r') {
                return;
            }
            position++;
        }
    }

    private void expect(char expected) {
        if (peek() != expected) {
            throw fail("expected '" + expected + "'");
        }
        position++;
    }

    private JsonValue value() {
        int next = peek();
        if (next < 0) {
            throw fail("unexpected end of input");
        }
        if (next == '{') {
            return object();
        }
        if (next == '[') {
            return array();
        }
        if (next == '"') {
            return new JsonString(string());
        }
        if (next == 't') {
            literal("true");
            return new JsonBoolean(true);
        }
        if (next == 'f') {
            literal("false");
            return new JsonBoolean(false);
        }
        if (next == 'n') {
            literal("null");
            return JsonNull.INSTANCE;
        }
        if (next == '-' || (next >= '0' && next <= '9')) {
            return number();
        }
        throw fail("unexpected byte 0x" + Integer.toHexString(next));
    }

    private void literal(String word) {
        for (int i = 0; i < word.length(); i++) {
            if (peek() != word.charAt(i)) {
                throw fail("invalid literal, expected " + word);
            }
            position++;
        }
    }

    private void enter() {
        depth++;
        if (depth > MAX_DEPTH) {
            throw fail("nesting is deeper than " + MAX_DEPTH + " containers");
        }
    }

    private void appendSegment(String segment) {
        pointer.append('/');
        for (int i = 0; i < segment.length(); i++) {
            char current = segment.charAt(i);
            if (current == '~') {
                pointer.append("~0");
            } else if (current == '/') {
                pointer.append("~1");
            } else {
                pointer.append(current);
            }
        }
    }

    private JsonObject object() {
        enter();
        position++;
        java.util.Map<String, JsonValue> members = new java.util.LinkedHashMap<>();
        skipWhitespace();
        if (peek() == '}') {
            position++;
            depth--;
            return new JsonObject(members);
        }
        while (true) {
            skipWhitespace();
            if (peek() != '"') {
                throw fail("expected a string key");
            }
            String key = string();
            int mark = pointer.length();
            appendSegment(key);
            if (members.containsKey(key)) {
                throw fail("duplicate key \"" + key + "\"");
            }
            skipWhitespace();
            expect(':');
            skipWhitespace();
            members.put(key, value());
            pointer.setLength(mark);
            skipWhitespace();
            int separator = peek();
            if (separator == ',') {
                position++;
            } else if (separator == '}') {
                position++;
                break;
            } else {
                throw fail("expected ',' or '}'");
            }
        }
        depth--;
        return new JsonObject(members);
    }

    private JsonArray array() {
        enter();
        position++;
        java.util.List<JsonValue> items = new java.util.ArrayList<>();
        skipWhitespace();
        if (peek() == ']') {
            position++;
            depth--;
            return new JsonArray(items);
        }
        while (true) {
            skipWhitespace();
            int mark = pointer.length();
            appendSegment(Integer.toString(items.size()));
            items.add(value());
            pointer.setLength(mark);
            skipWhitespace();
            int separator = peek();
            if (separator == ',') {
                position++;
            } else if (separator == ']') {
                position++;
                break;
            } else {
                throw fail("expected ',' or ']'");
            }
        }
        depth--;
        return new JsonArray(items);
    }

    private JsonNumber number() {
        int start = position;
        if (peek() == '-') {
            position++;
        }
        int first = peek();
        if (first == '0') {
            position++;
            if (isDigit(peek())) {
                throw fail("a number has a leading zero");
            }
        } else if (isDigit(first)) {
            skipDigits();
        } else {
            throw fail("a number needs a digit");
        }
        if (peek() == '.') {
            position++;
            if (!isDigit(peek())) {
                throw fail("a number needs a digit after the point");
            }
            skipDigits();
        }
        if (peek() == 'e' || peek() == 'E') {
            position++;
            if (peek() == '+' || peek() == '-') {
                position++;
            }
            if (!isDigit(peek())) {
                throw fail("a number needs a digit in its exponent");
            }
            skipDigits();
        }
        if (position - start > MAX_LEXEME) {
            throw fail("a number lexeme is longer than " + MAX_LEXEME + " characters");
        }
        return new JsonNumber(new String(input, start, position - start, java.nio.charset.StandardCharsets.US_ASCII));
    }

    private static boolean isDigit(int next) {
        return next >= '0' && next <= '9';
    }

    private void skipDigits() {
        while (isDigit(peek())) {
            position++;
        }
    }

    private String string() {
        position++;
        StringBuilder text = new StringBuilder();
        while (true) {
            int start = position;
            boolean ascii = true;
            while (position < input.length) {
                int next = input[position] & 0xFF;
                if (next == '"' || next == '\\' || next < 0x20) {
                    break;
                }
                if (next >= 0x80) {
                    ascii = false;
                }
                position++;
            }
            if (position >= input.length) {
                throw fail("unterminated string");
            }
            appendRun(text, start, ascii);
            int next = input[position] & 0xFF;
            if (next == '"') {
                position++;
                return text.toString();
            }
            if (next < 0x20) {
                throw fail("a raw control character in a string");
            }
            position++;
            escape(text);
        }
    }

    /** Appends the bytes from {@code start} to the cursor; a run ends at an ASCII byte, so it never splits a sequence. */
    private void appendRun(StringBuilder text, int start, boolean ascii) {
        if (ascii) {
            for (int i = start; i < position; i++) {
                text.append((char) input[i]);
            }
            return;
        }
        try {
            text.append(decoder.decode(java.nio.ByteBuffer.wrap(input, start, position - start)));
        } catch (java.nio.charset.CharacterCodingException malformed) {
            position = start;
            throw fail("invalid UTF-8 in a string", malformed);
        }
    }

    private void escape(StringBuilder text) {
        int code = peek();
        if (code < 0) {
            throw fail("unterminated escape");
        }
        position++;
        switch (code) {
            case '"' -> text.append('"');
            case '\\' -> text.append('\\');
            case '/' -> text.append('/');
            case 'b' -> text.append('\b');
            case 'f' -> text.append('\f');
            case 'n' -> text.append('\n');
            case 'r' -> text.append('\r');
            case 't' -> text.append('\t');
            case 'u' -> unicodeEscape(text);
            default -> throw fail("invalid escape");
        }
    }

    /** Reads the four digits after a backslash-u escape; a high surrogate must be joined by its low pair. */
    private void unicodeEscape(StringBuilder text) {
        char first = hex4();
        if (Character.isLowSurrogate(first)) {
            throw fail("a lone low surrogate escape");
        }
        if (Character.isHighSurrogate(first)) {
            if (peek() != '\\' || position + 1 >= input.length || input[position + 1] != 'u') {
                throw fail("a lone high surrogate escape");
            }
            position += 2;
            char second = hex4();
            if (!Character.isLowSurrogate(second)) {
                throw fail("a high surrogate escape without its low pair");
            }
            text.append(first).append(second);
            return;
        }
        text.append(first);
    }

    private char hex4() {
        int value = 0;
        for (int i = 0; i < 4; i++) {
            int next = peek();
            int digit;
            if (next >= '0' && next <= '9') {
                digit = next - '0';
            } else if (next >= 'a' && next <= 'f') {
                digit = next - 'a' + 10;
            } else if (next >= 'A' && next <= 'F') {
                digit = next - 'A' + 10;
            } else {
                throw fail("expected four hex digits");
            }
            value = value * 16 + digit;
            position++;
        }
        return (char) value;
    }
}
