// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

/**
 * Reads and writes JSON text.
 */
public final class Json {
    private Json() {
    }

    /**
     * Parses JSON text. The input size is not capped here; inside the SDK it is already bounded by the output
     * limits.
     *
     * @param text the JSON text
     * @return the value
     * @throws JsonException when the text is not JSON, or holds a lone surrogate
     */
    public static JsonValue parse(String text) {
        java.nio.ByteBuffer encoded;
        try {
            encoded = java.nio.charset.StandardCharsets.UTF_8.newEncoder()
                    .onMalformedInput(java.nio.charset.CodingErrorAction.REPORT)
                    .onUnmappableCharacter(java.nio.charset.CodingErrorAction.REPORT)
                    .encode(java.nio.CharBuffer.wrap(text));
        } catch (java.nio.charset.CharacterCodingException malformed) {
            throw new JsonException("the text holds a lone surrogate", malformed);
        }
        byte[] utf8 = new byte[encoded.remaining()];
        encoded.get(utf8);
        return JsonReader.read(utf8);
    }

    /**
     * Parses UTF-8 encoded JSON. A byte order mark is refused.
     *
     * @param utf8 the encoded document
     * @return the value
     * @throws JsonException when the bytes are not strict UTF-8 JSON
     */
    public static JsonValue parseUtf8(byte[] utf8) {
        return JsonReader.read(utf8);
    }

    /**
     * Writes a value as compact UTF-8 JSON.
     *
     * @param value the value
     * @return the encoded text
     */
    public static byte[] writeUtf8(JsonValue value) {
        return value.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8);
    }
}
