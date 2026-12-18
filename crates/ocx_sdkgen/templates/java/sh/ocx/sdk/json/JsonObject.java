// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.json;

import org.jspecify.annotations.Nullable;

/**
 * A JSON object. Members keep the order they were read in.
 *
 * @param members the members, copied into an unmodifiable map
 */
public record JsonObject(java.util.Map<String, JsonValue> members) implements JsonValue {
    /**
     * Copies the members; a key holding a lone surrogate is refused.
     */
    public JsonObject {
        java.util.Map<String, JsonValue> copy = new java.util.LinkedHashMap<>(members);
        for (String key : copy.keySet()) {
            JsonString.requireWellFormed(key);
        }
        members = java.util.Collections.unmodifiableMap(copy);
    }

    /**
     * Reads one member.
     *
     * @param key the member name
     * @return the member; {@code null} when absent, {@link JsonNull#INSTANCE} when {@code null} on the wire
     */
    public @Nullable JsonValue get(String key) {
        return members.get(key);
    }

    @Override
    public String toString() {
        return JsonWriter.write(this);
    }
}
