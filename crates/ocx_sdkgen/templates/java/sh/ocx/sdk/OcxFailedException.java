// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * <code>ocx</code> failed and printed an error document: a typed exit code, category and detail.
 *
 * <p>Branch on the typed getters. An exit code or detail this SDK does not know arrives in the same class
 * with <code>isKnown()</code> false.
 */
public final class OcxFailedException extends OcxException {
    private static final long serialVersionUID = 1L;

    private final String documentJson;
    private final boolean retryable;
    // The report types are not serializable, so the document travels as JSON text and is decoded again on
    // first use after a round trip.
    private transient sh.ocx.sdk.types.@Nullable ErrorDocument document;

    OcxFailedException(sh.ocx.sdk.types.ErrorDocument document) {
        super("ocx failed: " + document.getError().getMessage(), document.getCommand(), null);
        this.document = document;
        this.documentJson = document.toJson().toString();
        this.retryable = document.getError().getRetryable();
    }

    /**
     * Wraps an error document, so a caller can build the failure a test needs.
     *
     * @param document the error document
     * @return the failure that carries it
     */
    public static OcxFailedException of(sh.ocx.sdk.types.ErrorDocument document) {
        return new OcxFailedException(document);
    }

    /**
     * The error document the binary printed.
     *
     * @return the document
     */
    public sh.ocx.sdk.types.ErrorDocument getDocument() {
        sh.ocx.sdk.types.ErrorDocument cached = document;
        if (cached == null) {
            cached = sh.ocx.sdk.types.ErrorDocument.fromJson(sh.ocx.sdk.json.Json.parse(documentJson));
            document = cached;
        }
        return cached;
    }

    /**
     * The exit code of the failed command.
     *
     * @return the exit code, known or not
     */
    public sh.ocx.sdk.types.ExitCode getExitCode() {
        return getDocument().getExitCode();
    }

    /**
     * The coarse class of the error.
     *
     * @return the category, known or not
     */
    public sh.ocx.sdk.types.ErrorCategory getCategory() {
        return getDocument().getError().getKind();
    }

    /**
     * The specific error within its category.
     *
     * @return the detail, or null when the document names none
     */
    public sh.ocx.sdk.types.@Nullable ErrorDetail getDetail() {
        return getDocument().getError().getDetail();
    }

    /**
     * Tells whether the document marks the failure as retryable.
     *
     * @return the <code>retryable</code> flag of the document
     */
    @Override
    public boolean isRetryable() {
        return retryable;
    }
}
