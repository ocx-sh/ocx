// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * A typed key for one report document of the contract. Pass it to <code>Raw.decode</code> to read the
 * document a command printed as its report type.
 *
 * <p>Every key is a constant of <code>Roots</code>. A key reads the same in every SDK and survives two
 * roots that share one payload type.
 *
 * @param <T> the report type the key decodes to
 */
public final class Root<T extends sh.ocx.sdk.types.Model> {
    /** The root of the error document, whose version is the errors version and not a report version. */
    private static final String ERROR_ROOT = "ErrorDocument";

    private final String name;
    private final java.util.function.Function<sh.ocx.sdk.json.JsonValue, T> decoder;

    Root(String name, java.util.function.Function<sh.ocx.sdk.json.JsonValue, T> decoder) {
        this.name = name;
        this.decoder = decoder;
    }

    /**
     * The root name as the contract spells it.
     *
     * @return the name, such as <code>LockReport</code>
     */
    public String getName() {
        return name;
    }

    /**
     * The contract version this SDK was generated for.
     *
     * @return the version; read from the contract tables on each call, never inlined
     */
    public int getVersion() {
        return ERROR_ROOT.equals(name) ? Contract.errorsVersion() : Contract.reportVersion(name);
    }

    /**
     * Decodes a document after its <code>schema_version</code> matched.
     *
     * @throws OcxContractMismatchException when the version differs, before the payload is read
     * @throws sh.ocx.sdk.json.JsonException when the document is not an object or not this report
     */
    T decode(sh.ocx.sdk.json.JsonValue document) {
        return decode(document, null);
    }

    /** As {@link #decode(sh.ocx.sdk.json.JsonValue)}, naming the command that printed the document. */
    T decode(sh.ocx.sdk.json.JsonValue document, @Nullable String command) {
        if (!(document instanceof sh.ocx.sdk.json.JsonObject object)) {
            throw new sh.ocx.sdk.json.JsonException("the document is not a JSON object");
        }
        int expected = getVersion();
        int found = schemaVersion(object);
        if (found != expected) {
            String subject = ERROR_ROOT.equals(name) ? "the error document" : "report `" + name + "`";
            throw new OcxContractMismatchException(subject, command, expected, found);
        }
        return decoder.apply(document);
    }

    /** The <code>schema_version</code> of a document; a missing or non-integer value counts as zero. */
    private static int schemaVersion(sh.ocx.sdk.json.JsonObject object) {
        if (object.get("schema_version") instanceof sh.ocx.sdk.json.JsonNumber number && number.isIntegral()) {
            try {
                long value = number.longValueExact();
                return value >= 0 && value <= Integer.MAX_VALUE ? (int) value : 0;
            } catch (sh.ocx.sdk.json.JsonException e) {
                return 0;
            }
        }
        return 0;
    }
}
