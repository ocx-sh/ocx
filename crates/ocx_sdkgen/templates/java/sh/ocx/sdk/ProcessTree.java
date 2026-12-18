// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * Ends a child process and the processes it started.
 *
 * <p>The JDK starts no process group, so the tree is walked from the child's handle through {@link
 * ProcessHandle#children()}, breadth first. The snapshot only loses a process that has died, so it survives the
 * child's exit. The walk avoids {@link ProcessHandle#descendants()}: once the root has exited, that call takes any
 * process with the root's parent id, and Windows reuses ids. This JVM and its ancestors are never listed.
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
     * <p>A listed process that is still alive stays even when the walk no longer reaches it: a child that has exited
     * but is not yet reaped still reports alive while its children are already reparented. The walk goes into the
     * children of a handle only while that handle's own {@link ProcessHandle#isAlive()} holds, because that check
     * compares the recorded start time, so a handle whose id now belongs to another process proves nothing. A
     * process of this JVM or of its ancestors is skipped with its subtree, and a handle is walked once per refresh.
     * A parent precedes its children in the snapshot.
     */
    void refresh() {
        if (process.isAlive()) {
            java.util.Set<ProcessHandle> merged = new java.util.LinkedHashSet<>();
            for (ProcessHandle known : snapshot) {
                if (known.isAlive()) {
                    merged.add(known);
                }
            }
            java.util.Set<ProcessHandle> walked = new java.util.HashSet<>();
            java.util.ArrayDeque<ProcessHandle> queue = new java.util.ArrayDeque<>();
            queue.add(process.toHandle());
            while (!queue.isEmpty()) {
                ProcessHandle handle = queue.poll();
                if (!walked.add(handle) || !handle.isAlive()) {
                    continue;
                }
                for (ProcessHandle child : (Iterable<ProcessHandle>) handle.children()::iterator) {
                    if (!Own.PROCESSES.contains(child)) {
                        merged.add(child);
                        queue.add(child);
                    }
                }
            }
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

    /** This JVM and its ancestors, which the tree never lists: ending one of them would end the caller. */
    private static final class Own {
        private static final java.util.Set<ProcessHandle> PROCESSES = collect();

        private Own() {}

        private static java.util.Set<ProcessHandle> collect() {
            java.util.Set<ProcessHandle> found = new java.util.HashSet<>();
            java.util.Optional<ProcessHandle> next = java.util.Optional.of(ProcessHandle.current());
            // The bound stops a parent chain that loops after an id was reused.
            for (int depth = 0; depth < 256 && next.isPresent() && found.add(next.get()); depth++) {
                next = next.get().parent();
            }
            return java.util.Set.copyOf(found);
        }
    }
}
