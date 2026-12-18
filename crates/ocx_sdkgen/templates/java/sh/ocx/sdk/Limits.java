// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * How much output a buffered call may collect before its process is killed, how long a call may run, and
 * how long a cancelled or timed-out process has to wind down.
 *
 * <p>The object is immutable; each <code>with</code> method returns a copy. A stream call applies the
 * timeout and the cancel grace, and no output limit.
 */
public final class Limits {
    private static final long DEFAULT_MAX_STDOUT = 64L * 1024 * 1024;
    private static final long DEFAULT_MAX_STDERR = 4L * 1024 * 1024;
    private static final java.time.Duration DEFAULT_CANCEL_GRACE = java.time.Duration.ofSeconds(5);

    private final long maxStdout;
    private final long maxStderr;
    private final java.time.Duration cancelGrace;
    private final java.time.@Nullable Duration timeout;

    private Limits(long maxStdout, long maxStderr, java.time.Duration cancelGrace, java.time.@Nullable Duration timeout) {
        this.maxStdout = maxStdout;
        this.maxStderr = maxStderr;
        this.cancelGrace = cancelGrace;
        this.timeout = timeout;
    }

    /**
     * The limits a client starts with: 64 MiB of stdout, 4 MiB of stderr, a cancel grace of 5 seconds and no
     * timeout.
     *
     * @return the default limits
     */
    public static Limits defaults() {
        return new Limits(DEFAULT_MAX_STDOUT, DEFAULT_MAX_STDERR, DEFAULT_CANCEL_GRACE, null);
    }

    /**
     * Returns a copy with another stdout limit.
     *
     * @param bytes the most stdout bytes a buffered call collects, zero or more
     * @return a copy with the limit set
     */
    public Limits withMaxStdout(long bytes) {
        requireNotNegative(bytes, "the stdout limit");
        return new Limits(bytes, maxStderr, cancelGrace, timeout);
    }

    /**
     * Returns a copy with another stderr limit.
     *
     * @param bytes the most stderr bytes a buffered call collects, zero or more
     * @return a copy with the limit set
     */
    public Limits withMaxStderr(long bytes) {
        requireNotNegative(bytes, "the stderr limit");
        return new Limits(maxStdout, bytes, cancelGrace, timeout);
    }

    /**
     * Returns a copy with another cancel grace: how long a cancelled or timed-out process has to exit after
     * the interrupt before it is killed, and how long its output may stay open once it has exited. Windows
     * has no interrupt to send, so a process there is killed at once.
     *
     * @param grace the time to wait, zero or more
     * @return a copy with the grace set
     */
    public Limits withCancelGrace(java.time.Duration grace) {
        if (grace.isNegative()) {
            throw new IllegalArgumentException("the cancel grace must not be negative");
        }
        return new Limits(maxStdout, maxStderr, grace, timeout);
    }

    /**
     * Returns a copy with another timeout: how long one call may run, from the process start, before it is
     * ended and throws {@link OcxTimedOutException}. A retried call gives each attempt its own.
     *
     * @param timeout the deadline, or null for none
     * @return a copy with the timeout set
     */
    public Limits withTimeout(java.time.@Nullable Duration timeout) {
        if (timeout != null && timeout.isNegative()) {
            throw new IllegalArgumentException("the timeout must not be negative");
        }
        return new Limits(maxStdout, maxStderr, cancelGrace, timeout);
    }

    /**
     * The most stdout bytes a buffered call collects.
     *
     * @return the limit in bytes
     */
    public long getMaxStdout() {
        return maxStdout;
    }

    /**
     * The most stderr bytes a buffered call collects.
     *
     * @return the limit in bytes
     */
    public long getMaxStderr() {
        return maxStderr;
    }

    /**
     * The time a cancelled or timed-out process has to exit before it is killed.
     *
     * @return the grace
     */
    public java.time.Duration getCancelGrace() {
        return cancelGrace;
    }

    /**
     * The deadline of one call.
     *
     * @return the timeout, or null when a call has none
     */
    public java.time.@Nullable Duration getTimeout() {
        return timeout;
    }

    private static void requireNotNegative(long value, String what) {
        if (value < 0) {
            throw new IllegalArgumentException(what + " must not be negative");
        }
    }
}
