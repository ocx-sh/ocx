// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/** No <code>ocx</code> binary was found where the client looked. */
public final class OcxBinaryNotFoundException extends OcxException {
    private static final long serialVersionUID = 1L;

    private final String searched;

    OcxBinaryNotFoundException(String searched) {
        super("no ocx binary found in " + searched + "; set OCX_BINARY_PIN to the binary or put ocx on PATH", null, null);
        this.searched = searched;
    }

    /**
     * What was searched.
     *
     * @return the path or the search path that held no binary
     */
    public String getSearched() {
        return searched;
    }
}
