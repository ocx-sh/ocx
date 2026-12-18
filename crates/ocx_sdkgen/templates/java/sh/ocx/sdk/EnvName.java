// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * The name of one public environment variable. A value comes only from the constants of {@link PublicEnv} and
 * from {@link EnvPattern#fill}, so a name the contract does not publish cannot be written by accident.
 */
public final class EnvName {
    private final String name;
    private final boolean secret;

    EnvName(String name, boolean secret) {
        this.name = name;
        this.secret = secret;
    }

    /**
     * The name as the environment spells it.
     *
     * @return the variable name
     */
    public String getName() {
        return name;
    }

    /**
     * Whether the value of this variable must stay out of logs.
     *
     * @return true for a secret variable
     */
    public boolean isSecret() {
        return secret;
    }

    @Override
    public boolean equals(@Nullable Object other) {
        return other instanceof EnvName that && name.equals(that.name) && secret == that.secret;
    }

    @Override
    public int hashCode() {
        return name.hashCode() * 31 + Boolean.hashCode(secret);
    }

    @Override
    public String toString() {
        return name;
    }
}
