// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * Builds the environment of the child process.
 *
 * <p>{@link #build} is a pure function over ordered pairs, so a table of cases can test it on every operating system.
 * {@link #parent} is the one read of the process environment in the generated layer.
 */
final class ChildEnvironment {

    /** The variable that tells the child which binary it was started as. */
    private static final String PIN = "OCX_BINARY_PIN";

    private ChildEnvironment() {}

    /**
     * Returns the parent pairs, then the caller's changes, then the binary pin.
     *
     * <p>Only the caller removes anything: a pair with a value replaces the parent's variable of that name and a pair
     * without a value removes it. The pin is written last and replaces an entry of that name in any letter case.
     *
     * @param parent the inherited variables, kept in order and unchanged
     * @param caller the caller's changes in order; a null value removes the name
     * @param binary the binary the pin names
     * @param windowsNames whether two names that differ only in letter case are one variable
     * @return every variable the child sees, with the pin last
     */
    static java.util.List<java.util.Map.Entry<String, String>> build(
            java.util.List<java.util.Map.Entry<String, String>> parent,
            java.util.List<java.util.Map.Entry<String, @Nullable String>> caller,
            java.nio.file.Path binary,
            boolean windowsNames) {
        java.util.List<java.util.Map.Entry<String, String>> environment = new java.util.ArrayList<>(parent);
        for (java.util.Map.Entry<String, @Nullable String> change : caller) {
            String name = change.getKey();
            environment.removeIf(existing -> same(existing.getKey(), name, windowsNames));
            String value = change.getValue();
            if (value != null) {
                environment.add(new java.util.AbstractMap.SimpleImmutableEntry<>(name, value));
            }
        }
        environment.removeIf(existing -> same(existing.getKey(), PIN, true));
        environment.add(new java.util.AbstractMap.SimpleImmutableEntry<>(PIN, binary.toString()));
        return environment;
    }

    /**
     * Returns the environment of this process as ordered pairs.
     *
     * @return a snapshot of the inherited variables
     */
    static java.util.List<java.util.Map.Entry<String, String>> parent() {
        java.util.List<java.util.Map.Entry<String, String>> pairs = new java.util.ArrayList<>();
        for (java.util.Map.Entry<String, String> pair : System.getenv().entrySet()) {
            pairs.add(new java.util.AbstractMap.SimpleImmutableEntry<>(pair.getKey(), pair.getValue()));
        }
        return pairs;
    }

    /** Whether two names are one variable under the given rule. */
    private static boolean same(String left, String right, boolean ignoreCase) {
        return ignoreCase ? left.equalsIgnoreCase(right) : left.equals(right);
    }
}
