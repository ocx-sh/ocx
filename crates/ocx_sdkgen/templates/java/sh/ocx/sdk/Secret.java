// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * A value that reaches <code>ocx</code> on stdin and never in argv, such as a token.
 *
 * <p>The text form never shows the bytes.
 */
public final class Secret {
    private final byte[] bytes;

    private Secret(byte[] bytes) {
        this.bytes = bytes;
    }

    /**
     * Holds the UTF-8 bytes of <code>text</code>.
     *
     * @param text the secret value
     * @return the secret
     */
    public static Secret of(String text) {
        return new Secret(text.getBytes(java.nio.charset.StandardCharsets.UTF_8));
    }

    /**
     * Holds a copy of <code>bytes</code>.
     *
     * @param bytes the secret value
     * @return the secret
     */
    public static Secret ofBytes(byte[] bytes) {
        return new Secret(bytes.clone());
    }

    /** Hands out a fresh copy, so no caller can change the held bytes. */
    byte[] toBytes() {
        return bytes.clone();
    }

    /**
     * Hides the value.
     *
     * @return the text <code>&lt;redacted&gt;</code>
     */
    @Override
    public String toString() {
        return "<redacted>";
    }
}
