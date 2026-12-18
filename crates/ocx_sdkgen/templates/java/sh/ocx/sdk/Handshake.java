// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/** What the running <code>ocx</code> binary reports about itself. */
public final class Handshake {
    private final String version;
    private final sh.ocx.sdk.types.ContractVersions contract;

    Handshake(String version, sh.ocx.sdk.types.ContractVersions contract) {
        this.version = version;
        this.contract = contract;
    }

    /**
     * The version text the binary printed.
     *
     * @return the version, or <code>unknown</code> when the binary printed none
     */
    public String getVersion() {
        return version;
    }

    /**
     * The contract versions the binary reports.
     *
     * @return the errors, command and report versions
     */
    public sh.ocx.sdk.types.ContractVersions getContract() {
        return contract;
    }
}
