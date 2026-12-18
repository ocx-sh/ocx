// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * What a command returns when it can print a report and still fail. Both arms carry the report and only
 * the exit differs.
 *
 * @param <T> the report type
 */
public final class Outcome<T> {
    private final boolean success;
    private final T report;
    private final sh.ocx.sdk.types.ExitCode exitCode;

    Outcome(boolean success, T report, sh.ocx.sdk.types.ExitCode exitCode) {
        this.success = success;
        this.report = report;
        this.exitCode = exitCode;
    }

    /**
     * Tells whether the command exited with success.
     *
     * @return true for exit code zero
     */
    public boolean isSuccess() {
        return success;
    }

    /**
     * The report the command printed.
     *
     * @return the report, also when the command failed
     */
    public T getReport() {
        return report;
    }

    /**
     * The exit code of the command.
     *
     * @return the exit code
     */
    public sh.ocx.sdk.types.ExitCode getExitCode() {
        return exitCode;
    }
}
