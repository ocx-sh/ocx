// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * Receives the stderr of a command that ran, so a caller can show or log it.
 *
 * <p>This is the one type a caller implements, so it has one method for good. A Kotlin lambda and a Groovy
 * closure both convert to it.
 */
@FunctionalInterface
public interface StderrHandler {
    /**
     * Takes the stderr of one command.
     *
     * @param command the words of the command that ran, as the contract spells them
     * @param stderr the bytes the process wrote to stderr
     */
    void accept(String command, byte[] stderr);
}
