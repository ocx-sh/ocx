// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.types;

import org.jspecify.annotations.Nullable;

/** The decode and encode helpers the emitted types call; nothing here is for a caller. */
final class Wire {
    private Wire() {
    }

    /** Requires an object. */
    static sh.ocx.sdk.json.JsonObject object(sh.ocx.sdk.json.JsonValue value) {
        if (value instanceof sh.ocx.sdk.json.JsonObject object) {
            return object;
        }
        throw expected("an object", value);
    }

    /** Decodes a required property; absent and {@code null} are both errors naming the pointer. */
    static <T> T required(sh.ocx.sdk.json.JsonObject object, String name,
            java.util.function.Function<sh.ocx.sdk.json.JsonValue, T> decode) {
        sh.ocx.sdk.json.JsonValue value = object.get(name);
        if (value == null) {
            throw new sh.ocx.sdk.json.JsonException(prefix(name, "a required property is missing"));
        }
        if (value == sh.ocx.sdk.json.JsonNull.INSTANCE) {
            throw new sh.ocx.sdk.json.JsonException(prefix(name, "a required property is null"));
        }
        return decodeAt(name, value, decode);
    }

    /** Reads a required opaque property: only an absent key is an error, {@code null} is the value. */
    static sh.ocx.sdk.json.JsonValue requiredOpaque(sh.ocx.sdk.json.JsonObject object, String name) {
        sh.ocx.sdk.json.JsonValue value = object.get(name);
        if (value == null) {
            throw new sh.ocx.sdk.json.JsonException(prefix(name, "a required property is missing"));
        }
        return value;
    }

    /** Decodes an optional property; absent and {@code null} are both unset. */
    static <T> @Nullable T optional(sh.ocx.sdk.json.JsonObject object, String name,
            java.util.function.Function<sh.ocx.sdk.json.JsonValue, T> decode) {
        sh.ocx.sdk.json.JsonValue value = object.get(name);
        if (value == null || value == sh.ocx.sdk.json.JsonNull.INSTANCE) {
            return null;
        }
        return decodeAt(name, value, decode);
    }

    /** An array decoder; the result is unmodifiable. */
    static <T> java.util.function.Function<sh.ocx.sdk.json.JsonValue, java.util.List<T>> list(
            java.util.function.Function<sh.ocx.sdk.json.JsonValue, T> element) {
        return value -> {
            if (!(value instanceof sh.ocx.sdk.json.JsonArray array)) {
                throw expected("an array", value);
            }
            java.util.List<T> decoded = new java.util.ArrayList<>(array.items().size());
            for (int i = 0; i < array.items().size(); i++) {
                decoded.add(decodeAt(Integer.toString(i), array.items().get(i), element));
            }
            return java.util.Collections.unmodifiableList(decoded);
        };
    }

    /** An object decoder; the result is unmodifiable and keeps the wire order. */
    static <T> java.util.function.Function<sh.ocx.sdk.json.JsonValue, java.util.Map<String, T>> map(
            java.util.function.Function<sh.ocx.sdk.json.JsonValue, T> element) {
        return value -> {
            sh.ocx.sdk.json.JsonObject object = object(value);
            java.util.Map<String, T> decoded = new java.util.LinkedHashMap<>();
            for (java.util.Map.Entry<String, sh.ocx.sdk.json.JsonValue> member : object.members().entrySet()) {
                decoded.put(member.getKey(), decodeAt(member.getKey(), member.getValue(), element));
            }
            return java.util.Collections.unmodifiableMap(decoded);
        };
    }

    /** Requires a string. */
    static String string(sh.ocx.sdk.json.JsonValue value) {
        if (value instanceof sh.ocx.sdk.json.JsonString string) {
            return string.value();
        }
        throw expected("a string", value);
    }

    /** Requires a boolean. */
    static Boolean bool(sh.ocx.sdk.json.JsonValue value) {
        if (value instanceof sh.ocx.sdk.json.JsonBoolean bool) {
            return bool.value();
        }
        throw expected("a boolean", value);
    }

    /** Requires an integral lexeme that fits a long; {@code 1.0} and {@code 1e3} are refused. */
    static Long integer(sh.ocx.sdk.json.JsonValue value) {
        if (value instanceof sh.ocx.sdk.json.JsonNumber number) {
            return number.longValueExact();
        }
        throw expected("an integer", value);
    }

    /** Requires a number that {@code BigDecimal} can hold. */
    static java.math.BigDecimal decimal(sh.ocx.sdk.json.JsonValue value) {
        if (value instanceof sh.ocx.sdk.json.JsonNumber number) {
            return number.decimalValue();
        }
        throw expected("a number", value);
    }

    /** Keeps the subtree as it is. */
    static sh.ocx.sdk.json.JsonValue opaque(sh.ocx.sdk.json.JsonValue value) {
        return value;
    }

    /** Indexes string-valued constants by their value; a repeated value is a generator bug. */
    @SafeVarargs
    static <T extends Model> java.util.Map<String, T> index(T... entries) {
        java.util.Map<String, T> byValue = new java.util.LinkedHashMap<>();
        for (T entry : entries) {
            if (!(entry.toJson() instanceof sh.ocx.sdk.json.JsonString key)) {
                throw new IllegalArgumentException("an index entry needs a string value");
            }
            if (byValue.put(key.value(), entry) != null) {
                throw new IllegalArgumentException("the value " + key.value() + " is indexed twice");
            }
        }
        return java.util.Collections.unmodifiableMap(byValue);
    }

    /** Indexes integer-valued constants by their value; a repeated value is a generator bug. */
    @SafeVarargs
    static <T extends Model> java.util.Map<Long, T> indexByNumber(T... entries) {
        java.util.Map<Long, T> byValue = new java.util.LinkedHashMap<>();
        for (T entry : entries) {
            if (!(entry.toJson() instanceof sh.ocx.sdk.json.JsonNumber key)) {
                throw new IllegalArgumentException("an index entry needs an integer value");
            }
            if (byValue.put(key.longValueExact(), entry) != null) {
                throw new IllegalArgumentException("the value " + key.lexeme() + " is indexed twice");
            }
        }
        return java.util.Collections.unmodifiableMap(byValue);
    }

    /** Starts an object whose members are written in the order they are put. */
    static Members build() {
        return new Members();
    }

    /** Starts the object of a union arm, with its {@code type} member first. */
    static Members arm(String tag) {
        return new Members().put("type", tag);
    }

    /** Escapes one RFC 6901 segment. */
    static String escape(String segment) {
        return segment.replace("~", "~0").replace("/", "~1");
    }

    private static <T> T decodeAt(String segment, sh.ocx.sdk.json.JsonValue value,
            java.util.function.Function<sh.ocx.sdk.json.JsonValue, T> decode) {
        try {
            return decode.apply(value);
        } catch (sh.ocx.sdk.json.JsonException failure) {
            throw new sh.ocx.sdk.json.JsonException(prefix(segment, String.valueOf(failure.getMessage())), failure);
        }
    }

    /** Puts {@code segment} in front of a message, extending a pointer the message already starts with. */
    private static String prefix(String segment, String message) {
        String head = "/" + escape(segment);
        return message.startsWith("/") ? head + message : head + ": " + message;
    }

    private static sh.ocx.sdk.json.JsonException expected(String what, sh.ocx.sdk.json.JsonValue found) {
        return new sh.ocx.sdk.json.JsonException("expected " + what + ", found " + describe(found));
    }

    private static String describe(sh.ocx.sdk.json.JsonValue value) {
        if (value instanceof sh.ocx.sdk.json.JsonObject) {
            return "an object";
        }
        if (value instanceof sh.ocx.sdk.json.JsonArray) {
            return "an array";
        }
        if (value instanceof sh.ocx.sdk.json.JsonString) {
            return "a string";
        }
        if (value instanceof sh.ocx.sdk.json.JsonNumber) {
            return "a number";
        }
        if (value instanceof sh.ocx.sdk.json.JsonBoolean) {
            return "a boolean";
        }
        return "null";
    }

    /** Builds a JSON object member by member. */
    static final class Members {
        private final java.util.Map<String, sh.ocx.sdk.json.JsonValue> members = new java.util.LinkedHashMap<>();

        private Members() {
        }

        /** Writes a model, scalar, JSON value, or a list or map of those. */
        Members put(String name, Object value) {
            members.put(name, write(value));
            return this;
        }

        /** Writes the member unless {@code value} is {@code null}. */
        Members putOptional(String name, @Nullable Object value) {
            if (value != null) {
                put(name, value);
            }
            return this;
        }

        sh.ocx.sdk.json.JsonObject done() {
            return new sh.ocx.sdk.json.JsonObject(members);
        }

        private static sh.ocx.sdk.json.JsonValue write(Object value) {
            if (value instanceof Model model) {
                return model.toJson();
            }
            if (value instanceof sh.ocx.sdk.json.JsonValue json) {
                return json;
            }
            if (value instanceof String string) {
                return new sh.ocx.sdk.json.JsonString(string);
            }
            if (value instanceof Boolean bool) {
                return new sh.ocx.sdk.json.JsonBoolean(bool);
            }
            if (value instanceof Long number) {
                return sh.ocx.sdk.json.JsonNumber.of(number);
            }
            if (value instanceof java.math.BigDecimal decimal) {
                return new sh.ocx.sdk.json.JsonNumber(decimal.toString());
            }
            if (value instanceof java.util.List<?> list) {
                java.util.List<sh.ocx.sdk.json.JsonValue> items = new java.util.ArrayList<>(list.size());
                for (Object item : list) {
                    items.add(write(item));
                }
                return new sh.ocx.sdk.json.JsonArray(items);
            }
            if (value instanceof java.util.Map<?, ?> map) {
                java.util.Map<String, sh.ocx.sdk.json.JsonValue> entries = new java.util.LinkedHashMap<>();
                for (java.util.Map.Entry<?, ?> entry : map.entrySet()) {
                    entries.put(String.valueOf(entry.getKey()), write(entry.getValue()));
                }
                return new sh.ocx.sdk.json.JsonObject(entries);
            }
            throw new IllegalArgumentException("cannot write a " + value.getClass().getName());
        }
    }
}
