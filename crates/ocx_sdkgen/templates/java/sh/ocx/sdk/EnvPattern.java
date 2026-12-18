// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * A public variable whose name carries one <code>{...}</code> placeholder, such as one variable per registry.
 */
public final class EnvPattern {
    private final String pattern;
    private final boolean secret;

    EnvPattern(String pattern, boolean secret) {
        this.pattern = pattern;
        this.secret = secret;
    }

    /**
     * The declared name, placeholder included.
     *
     * @return the pattern
     */
    public String getPattern() {
        return pattern;
    }

    /**
     * The name with the placeholder replaced by <code>segment</code>, exactly as given: the SDK neither changes
     * the case nor the characters of the segment.
     *
     * @param segment the text that stands for the placeholder
     * @return the variable name
     */
    public EnvName fill(String segment) {
        int open = pattern.indexOf('{');
        if (open < 0) {
            return new EnvName(pattern, secret);
        }
        int close = pattern.indexOf('}', open);
        String tail = close < 0 ? "" : pattern.substring(close + 1);
        return new EnvName(pattern.substring(0, open) + segment + tail, secret);
    }

    /**
     * Whether the value of a variable of this pattern must stay out of logs.
     *
     * @return true for a secret variable
     */
    public boolean isSecret() {
        return secret;
    }

    @Override
    public boolean equals(@Nullable Object other) {
        return other instanceof EnvPattern that && pattern.equals(that.pattern) && secret == that.secret;
    }

    @Override
    public int hashCode() {
        return pattern.hashCode() * 31 + Boolean.hashCode(secret);
    }

    @Override
    public String toString() {
        return pattern;
    }
}
