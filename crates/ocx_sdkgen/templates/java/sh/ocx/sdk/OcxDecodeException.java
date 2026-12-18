// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/** The output is not the document the contract describes. */
public final class OcxDecodeException extends OcxException {
    private static final long serialVersionUID = 1L;

    OcxDecodeException(String command, sh.ocx.sdk.json.JsonException cause) {
        super(
                "ocx printed output the contract does not describe: " + cause.getMessage()
                        + "; update ocx or the SDK",
                command,
                cause);
    }
}
