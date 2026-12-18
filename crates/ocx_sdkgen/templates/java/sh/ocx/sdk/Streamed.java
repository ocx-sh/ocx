// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * What a stream call returns once the child has ended and every byte has reached the caller's streams.
 *
 * <p>A failure of <code>ocx</code> itself never arrives here: it throws instead.
 */
public final class Streamed {
    private final sh.ocx.sdk.types.ExitCode exitCode;
    private final String command;

    Streamed(sh.ocx.sdk.types.ExitCode exitCode, String command) {
        this.exitCode = exitCode;
        this.command = command;
    }

    /**
     * The exit code of the child.
     *
     * @return the exit code of the program that ran, never an <code>ocx</code> failure
     */
    public sh.ocx.sdk.types.ExitCode getExitCode() {
        return exitCode;
    }

    /**
     * The command that ran.
     *
     * @return the command words, as the contract spells them
     */
    public String getCommand() {
        return command;
    }
}
