// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * Ends the calls it is attached to. A running process is interrupted, killed when it outlasts the cancel
 * grace of its {@link Limits}, and the call throws {@link OcxCancelledException}.
 */
public final class CancelToken {
    private final java.util.concurrent.atomic.AtomicBoolean cancelled = new java.util.concurrent.atomic.AtomicBoolean();

    /** Creates a token that is not cancelled. */
    public CancelToken() {
        // The state lives in the field initialiser.
    }

    /** Cancels every call this token is attached to; calling it twice is harmless. */
    public void cancel() {
        cancelled.set(true);
    }

    /**
     * Tells whether {@link #cancel()} has been called.
     *
     * @return true once the token is cancelled, and for good
     */
    public boolean isCancelled() {
        return cancelled.get();
    }
}
