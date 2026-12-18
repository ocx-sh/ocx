// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * The root of every failure of the SDK. It is unchecked, so a Kotlin or Groovy caller and a lambda need no
 * declaration.
 *
 * <p>The constructor is package-private, so no code outside this package adds a kind. Branch on the class
 * and on the typed getters, never on the message.
 */
public abstract class OcxException extends RuntimeException {
    private static final long serialVersionUID = 1L;

    private final @Nullable String command;

    OcxException(String message, @Nullable String command, @Nullable Throwable cause) {
        super(message, cause);
        this.command = command;
    }

    /**
     * The command words as the contract spells them, such as <code>package push</code>.
     *
     * @return the words, or null when no command ran
     */
    public @Nullable String getCommand() {
        return command;
    }

    /**
     * Tells whether the same call may succeed when it runs again unchanged.
     *
     * @return what the wire says; false unless a subclass overrides it
     */
    public boolean isRetryable() {
        return false;
    }
}
