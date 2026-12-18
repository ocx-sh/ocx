// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/** The binary predates the machine-interface contract. */
public final class OcxUnsupportedException extends OcxException {
    private static final long serialVersionUID = 1L;

    private final String found;
    private final String minimum;

    OcxUnsupportedException(String found) {
        super(describe(found, Contract.MINIMUM_OCX), null, null);
        this.found = found;
        this.minimum = Contract.MINIMUM_OCX;
    }

    /**
     * The version the binary printed.
     *
     * @return the version text, or <code>unknown</code>
     */
    public String getFound() {
        return found;
    }

    /**
     * The oldest binary this SDK supports.
     *
     * @return the version text; a method, so an upgraded SDK never reads a stale value
     */
    public String getMinimum() {
        return minimum;
    }

    private static String describe(String found, String minimum) {
        return "`ocx version` reports ocx " + found + ", which predates the contract that starts at " + minimum
                + "; update ocx to " + minimum + " or later";
    }
}
