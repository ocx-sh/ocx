// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.types;

/**
 * The base of every contract type. A caller reads it and never extends it: the constructor is package-private.
 */
public abstract class Model {
    Model() {
    }

    /**
     * Writes the value back as JSON: known fields in contract order, a union's {@code type} first, unset optional
     * fields omitted, an unknown enum value or union object verbatim.
     *
     * @return the JSON value; decoding it yields an equal instance
     */
    public abstract sh.ocx.sdk.json.JsonValue toJson();

    /**
     * Reports every unknown value below this one to {@code unknowns}.
     *
     * @param unknowns the walker, positioned at this value
     */
    abstract void walk(Unknowns unknowns);

    /**
     * Lists every enum value and union variant this SDK was not generated for.
     *
     * @return sorted RFC 6901 pointers; a union's pointer addresses its whole object; empty when all was known
     */
    public final java.util.List<String> unknownPointers() {
        Unknowns unknowns = new Unknowns();
        walk(unknowns);
        return unknowns.pointers();
    }

    /**
     * The compact JSON of this value. It does not redact: the contract marks no report field secret.
     *
     * @return the compact JSON text
     */
    @Override
    public final String toString() {
        return toJson().toString();
    }
}
