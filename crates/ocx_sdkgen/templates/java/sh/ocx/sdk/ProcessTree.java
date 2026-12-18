// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * Ends a child process and the processes it started.
 *
 * <p>The JDK starts no process group, so the tree is the child's descendants as {@link ProcessHandle} lists them
 * while the child lives. The snapshot is refreshed during the wait and only loses a process that has died, so it
 * survives the child's exit.
 */
final class ProcessTree {

    /** How many times the kill is repeated while something still lives. */
    private static final int ROUNDS = 3;

    /** The longest the kill waits for the child to die after one round, in nanoseconds. */
    private static final long ROUND_WAIT_NANOS = 1_000_000_000L;

    private final Process process;
    private final boolean stream;
    private java.util.List<ProcessHandle> snapshot = java.util.List.of();

    /**
     * Creates the tree of a started child.
     *
     * @param process the child
     * @param stream whether the call is a stream call, whose child is signalled through its handle only because
     *     the process's own kill would close its stdin under a blocked write
     */
    ProcessTree(Process process, boolean stream) {
        this.process = process;
        this.stream = stream;
    }

    /**
     * Adds the child's current descendants to the snapshot while the child lives, and drops the dead ones.
     *
     * <p>A listed process that is still alive stays even when {@link ProcessHandle#descendants()} no longer lists
     * it: a child that has exited but is not yet reaped still reports alive while its children are already
     * reparented, so the list is empty in that window.
     */
    void refresh() {
        if (process.isAlive()) {
            java.util.Set<ProcessHandle> merged = new java.util.LinkedHashSet<>();
            for (ProcessHandle known : snapshot) {
                if (known.isAlive()) {
                    merged.add(known);
                }
            }
            process.descendants().forEach(merged::add);
            snapshot = new java.util.ArrayList<>(merged);
        }
    }

    /**
     * Asks the tree to stop, gives the child {@code graceNanos} to exit, then kills what is left.
     *
     * <p>Where the platform has no normal termination the tree is killed at once. The grace wait ends early when the
     * calling thread is interrupted again, and the interrupt flag is set again before this returns.
     *
     * @param graceNanos how long the child may take to exit after the request
     */
    void terminate(long graceNanos) {
        boolean interrupted = false;
        if (process.supportsNormalTermination()) {
            refresh();
            process.toHandle().destroy();
            for (ProcessHandle handle : snapshot) {
                handle.destroy();
            }
            try {
                process.waitFor(graceNanos, java.util.concurrent.TimeUnit.NANOSECONDS);
            } catch (InterruptedException skipped) {
                interrupted = true;
            }
        }
        interrupted |= killRounds();
        if (interrupted) {
            Thread.currentThread().interrupt();
        }
    }

    /** Kills the child and its descendants at once. */
    void kill() {
        if (killRounds()) {
            Thread.currentThread().interrupt();
        }
    }

    /** Kills every process of the last snapshot that still lives, for a pipe the child's exit left held open. */
    void killLeftovers() {
        for (int index = snapshot.size() - 1; index >= 0; index--) {
            snapshot.get(index).destroyForcibly();
        }
    }

    /**
     * Runs up to three rounds of a forcible kill, deepest process first, until nothing of the tree lives.
     *
     * @return whether the calling thread was interrupted while it waited
     */
    private boolean killRounds() {
        boolean interrupted = false;
        for (int round = 0; round < ROUNDS; round++) {
            refresh();
            // The snapshot lists a parent before its children, so reversing it kills the deepest first.
            java.util.List<ProcessHandle> targets = snapshot;
            for (int index = targets.size() - 1; index >= 0; index--) {
                targets.get(index).destroyForcibly();
            }
            if (stream) {
                process.toHandle().destroyForcibly();
            } else {
                process.destroyForcibly();
            }
            try {
                process.waitFor(ROUND_WAIT_NANOS, java.util.concurrent.TimeUnit.NANOSECONDS);
            } catch (InterruptedException skipped) {
                interrupted = true;
            }
            if (!process.isAlive() && targets.stream().noneMatch(ProcessHandle::isAlive)) {
                break;
            }
        }
        return interrupted;
    }
}
