// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

/**
 * A JSON number, kept as the text it was read from, so a value of any range survives unchanged.
 *
 * @param lexeme the RFC 8259 number text, at most 1,000 characters
 */
public record JsonNumber(String lexeme) implements JsonValue {
    private static final int MAX_LEXEME = 1_000;
    private static final java.util.regex.Pattern NUMBER =
            java.util.regex.Pattern.compile("-?(?:0|[1-9][0-9]*)(?:\\.[0-9]+)?(?:[eE][+-]?[0-9]+)?");
    private static final java.util.regex.Pattern INTEGRAL = java.util.regex.Pattern.compile("-?(?:0|[1-9][0-9]*)");

    /**
     * Validates the lexeme against RFC 8259 and the length cap that bounds the {@code BigDecimal} parse.
     */
    public JsonNumber {
        if (lexeme.length() > MAX_LEXEME) {
            throw new JsonException("a number lexeme is longer than " + MAX_LEXEME + " characters");
        }
        if (!NUMBER.matcher(lexeme).matches()) {
            throw new JsonException("not an RFC 8259 number: " + lexeme);
        }
    }

    /**
     * Writes a {@code long} as its decimal lexeme.
     *
     * @param value the number
     * @return the number value
     */
    public static JsonNumber of(long value) {
        return new JsonNumber(Long.toString(value));
    }

    /**
     * Whether the lexeme has neither a fraction nor an exponent.
     *
     * @return {@code true} for an integral lexeme, whatever its size
     */
    public boolean isIntegral() {
        return INTEGRAL.matcher(lexeme).matches();
    }

    /**
     * Reads the lexeme as a {@code long}.
     *
     * @return the exact value
     * @throws JsonException when the lexeme is not integral or does not fit a {@code long}
     */
    public long longValueExact() {
        if (isIntegral()) {
            try {
                return Long.parseLong(lexeme);
            } catch (NumberFormatException outOfRange) {
                throw new JsonException("an integer does not fit a long: " + lexeme, outOfRange);
            }
        }
        throw new JsonException("expected an integer, found " + lexeme);
    }

    /**
     * Reads the lexeme as a decimal.
     *
     * @return the exact value
     * @throws JsonException when {@code BigDecimal} cannot hold the lexeme, such as {@code 1e99999999999}
     */
    public java.math.BigDecimal decimalValue() {
        try {
            return new java.math.BigDecimal(lexeme);
        } catch (NumberFormatException unsupported) {
            throw new JsonException("a number cannot be held as a decimal: " + lexeme, unsupported);
        }
    }

    @Override
    public String toString() {
        return lexeme;
    }
}
