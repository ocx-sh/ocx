// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * One variable <code>ocx</code> documents as public.
 */
public final class EnvVar {
    private final String name;
    private final String value;
    private final String summary;
    private final boolean secret;

    EnvVar(String name, String value, String summary, boolean secret) {
        this.name = name;
        this.value = value;
        this.summary = summary;
        this.secret = secret;
    }

    /**
     * The declared name, with the placeholder of a pattern kept.
     *
     * @return the name
     */
    public String getName() {
        return name;
    }

    /**
     * The kind of value the variable takes, as the contract spells it.
     *
     * @return the value kind
     */
    public String getValue() {
        return value;
    }

    /**
     * What the variable does, in one line.
     *
     * @return the summary
     */
    public String getSummary() {
        return summary;
    }

    /**
     * Whether the value of this variable must stay out of logs.
     *
     * @return true for a secret variable
     */
    public boolean isSecret() {
        return secret;
    }

    /**
     * Whether <code>name</code> is the declared <code>pattern</code>. A <code>{...}</code> in the pattern stands
     * for one or more characters, and names compare ignoring ASCII case, as the environment does on Windows.
     */
    static boolean matches(String pattern, String name) {
        int open = pattern.indexOf('{');
        int close = open < 0 ? -1 : pattern.indexOf('}', open);
        if (open < 0) {
            return pattern.equalsIgnoreCase(name);
        }
        if (close < 0 || name.length() <= open || !name.regionMatches(true, 0, pattern, 0, open)) {
            return false;
        }
        String tail = pattern.substring(close + 1);
        for (int start = open + 1; start <= name.length(); start++) {
            if (matches(tail, name.substring(start))) {
                return true;
            }
        }
        return false;
    }

    @Override
    public String toString() {
        return name;
    }
}
