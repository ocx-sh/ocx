// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * Runs one {@code ocx} process and waits for it.
 *
 * <p>No shell runs. The calling thread polls the child every 5 ms for exit, cancellation, an interrupt and the
 * deadline, and a bounded read of each pipe keeps a child that writes without end from filling the heap. A call
 * that is cut short ends the child and the processes it started through {@link ProcessTree}, and it never returns
 * with the child still running.
 */
final class Spawn {

    /** How often a running child is checked, in milliseconds. */
    private static final long POLL_MILLIS = 5L;

    /** How many polls pass between two descendant snapshots, which is every 100 ms. */
    private static final int REFRESH_TURNS = 20;

    /** The least time the pipes get to drain after the child exited, so a zero grace cannot fail a finished run. */
    private static final long DRAIN_FLOOR_NANOS = 1_000_000_000L;

    /** The longest span a wait is given, so adding it to the clock cannot overflow. */
    private static final long NANOS_CAP = Long.MAX_VALUE / 4;

    private Spawn() {}

    /**
     * Runs the process of a buffered call and returns what it wrote.
     *
     * @param launcher starts the process
     * @param argv the binary, then its arguments
     * @param environment every variable the child sees
     * @param stdin the bytes to write to the child's stdin, or null for end of file at once
     * @param limits the output limits, the grace period and the deadline
     * @param cancel the token that cancels the call, or null
     * @param command the command words, for the exceptions
     * @return the exit code and both outputs
     * @throws OcxSpawnException when the process cannot start, or its output stays open after it exited
     * @throws OcxOutputTooLargeException when stdout or stderr pass their limit
     * @throws OcxCancelledException when the token fires or the calling thread is interrupted
     * @throws OcxTimedOutException when the call outlasts the deadline
     */
    static Raw run(
            Launcher launcher,
            java.util.List<String> argv,
            java.util.List<java.util.Map.Entry<String, String>> environment,
            @Nullable Secret stdin,
            Limits limits,
            @Nullable CancelToken cancel,
            String command) {
        Process process = launch(launcher, argv, environment, stdin != null, command);
        Call call = new Call(process, limits, cancel, command, null);
        try {
            String pid = Long.toString(process.pid());
            Capture stdout = Capture.start("ocx-sdk-stdout-" + pid, process.getInputStream(), limits.getMaxStdout());
            Capture stderr = Capture.start("ocx-sdk-stderr-" + pid, process.getErrorStream(), limits.getMaxStderr());
            call.stdout = stdout;
            call.stderr = stderr;
            Thread writer = stdin == null ? null : writeSecret("ocx-sdk-stdin-" + pid, process, stdin);
            boolean exited = false;
            int turn = 0;
            while (!exited) {
                call.check(false);
                if (turn++ % REFRESH_TURNS == 0) {
                    call.tree.refresh();
                }
                exited = call.waitTurn();
            }
            long exitedAt = System.nanoTime();
            while (!(stdout.isEnded() && stderr.isEnded() && (writer == null || !writer.isAlive()))) {
                call.check(true);
                if (System.nanoTime() - exitedAt >= call.drainNanos) {
                    call.tree.killLeftovers();
                    throw heldOpen(command);
                }
                call.pause();
            }
            OcxOutputTooLargeException over = call.overflow();
            if (over != null) {
                call.tree.kill();
                throw over;
            }
            return new Raw(sh.ocx.sdk.types.ExitCode.of(process.exitValue()), stdout.bytes(), stderr.bytes(), command);
        } finally {
            if (process.isAlive()) {
                call.tree.kill();
            }
        }
    }

    /**
     * Runs the process of a stream call, passing its stdin, stdout and stderr through the caller's streams.
     *
     * <p>A stdout that is one whole error document of this call is withheld and thrown as the exception. No output
     * limit applies, and the caller's streams are never closed.
     *
     * @param launcher starts the process
     * @param argv the binary, then its arguments
     * @param environment every variable the child sees
     * @param stdin the secret to write to the child's stdin, or null; never together with a caller stdin
     * @param stdio the caller's streams
     * @param limits the grace period and the deadline
     * @param cancel the token that cancels the call, or null
     * @param command the command words, for the exceptions
     * @return the child's exit code
     * @throws OcxFailedException when the child printed this call's error document and exited with its code
     * @throws OcxSpawnException when the process cannot start, a caller stream fails or the output stays open
     * @throws OcxCancelledException when the token fires or the calling thread is interrupted
     * @throws OcxTimedOutException when the call outlasts the deadline
     */
    static Streamed stream(
            Launcher launcher,
            java.util.List<String> argv,
            java.util.List<java.util.Map.Entry<String, String>> environment,
            @Nullable Secret stdin,
            Stdio stdio,
            Limits limits,
            @Nullable CancelToken cancel,
            String command) {
        java.io.InputStream callerStdin = stdio.stdin();
        boolean stdinPipe = stdin != null || callerStdin != null;
        Process process = launch(launcher, argv, environment, stdinPipe, command);
        java.util.concurrent.atomic.AtomicReference<@Nullable Throwable> failure =
                new java.util.concurrent.atomic.AtomicReference<>();
        Call call = new Call(process, limits, cancel, command, failure);
        Pump stdout = null;
        Pump stderr = null;
        Pump input = null;
        try {
            String pid = Long.toString(process.pid());
            stdout = Pump.output(
                    "ocx-sdk-stdout-" + pid, process, process.getInputStream(), stdio.stdout(), true, command, failure);
            call.heldStdout = stdout;
            stderr = Pump.output(
                    "ocx-sdk-stderr-" + pid, process, process.getErrorStream(), stdio.stderr(), false, command, failure);
            if (stdinPipe) {
                input = Pump.input("ocx-sdk-stdin-" + pid, callerStdin, stdin, process.getOutputStream(), failure);
            }
            boolean exited = false;
            int turn = 0;
            while (true) {
                call.check(exited);
                if (exited) {
                    call.pause();
                } else {
                    if (turn++ % REFRESH_TURNS == 0) {
                        call.tree.refresh();
                    }
                    exited = call.waitTurn();
                }
                if (exited && stdout.isEnded() && stderr.isEnded()) {
                    break;
                }
                if (exited && (stdout.exitWaitNanos() > call.drainNanos || stderr.exitWaitNanos() > call.drainNanos)) {
                    call.tree.killLeftovers();
                    throw heldOpen(command);
                }
            }
            call.checkFailure();
            sh.ocx.sdk.types.ErrorDocument document = stdout.heldDocument();
            if (document != null) {
                throw OcxFailedException.of(document);
            }
            return new Streamed(sh.ocx.sdk.types.ExitCode.of(process.exitValue()), command);
        } finally {
            // The ladder closed the stdout gate before it ran; these close all three, so no caller write starts
            // once the call is over.
            if (stdout != null) {
                stdout.retire();
            }
            if (stderr != null) {
                stderr.retire();
            }
            if (input != null) {
                input.retire();
            }
            if (process.isAlive()) {
                call.tree.kill();
            }
        }
    }

    private static Process launch(
            Launcher launcher,
            java.util.List<String> argv,
            java.util.List<java.util.Map.Entry<String, String>> environment,
            boolean stdinPipe,
            String command) {
        try {
            return launcher.start(argv, environment, stdinPipe);
        } catch (java.io.IOException failed) {
            throw new OcxSpawnException("the ocx process could not be started", command, failed);
        }
    }

    private static OcxSpawnException heldOpen(String command) {
        return new OcxSpawnException("the output stayed open after ocx exited", command, null);
    }

    /** Writes the secret to the child's stdin on a daemon thread, then closes the pipe. */
    private static Thread writeSecret(String name, Process process, Secret secret) {
        Thread writer = new Thread(
                () -> {
                    byte[] bytes = secret.toBytes();
                    try (java.io.OutputStream pipe = process.getOutputStream()) {
                        pipe.write(bytes);
                        pipe.flush();
                    } catch (java.io.IOException gone) {
                        // The child may exit without reading its stdin; the exit status is what reports that.
                    } finally {
                        java.util.Arrays.fill(bytes, (byte) 0);
                    }
                },
                name);
        writer.setDaemon(true);
        writer.start();
        return writer;
    }

    /** Converts a span to nanoseconds, capped so that adding it to the clock cannot overflow. */
    private static long nanos(java.time.Duration span) {
        try {
            return Math.min(span.toNanos(), NANOS_CAP);
        } catch (ArithmeticException tooLong) {
            return NANOS_CAP;
        }
    }

    /** The state of one call: the child, how it is ended and the checks of one turn of the wait loop. */
    private static final class Call {
        private final Process process;
        private final Limits limits;
        private final @Nullable CancelToken cancel;
        private final String command;
        private final java.util.concurrent.atomic.@Nullable AtomicReference<@Nullable Throwable> failure;
        private final ProcessTree tree;
        private final long graceNanos;
        private final long drainNanos;
        private final java.time.@Nullable Duration timeout;
        private final long timeoutNanos;
        private final long startedAt = System.nanoTime();
        private @Nullable Pump heldStdout;
        private @Nullable Capture stdout;
        private @Nullable Capture stderr;

        Call(
                Process process,
                Limits limits,
                @Nullable CancelToken cancel,
                String command,
                java.util.concurrent.atomic.@Nullable AtomicReference<@Nullable Throwable> failure) {
            this.process = process;
            this.limits = limits;
            this.cancel = cancel;
            this.command = command;
            this.failure = failure;
            this.tree = new ProcessTree(process, failure != null);
            this.graceNanos = nanos(limits.getCancelGrace());
            this.drainNanos = Math.max(graceNanos, DRAIN_FLOOR_NANOS);
            this.timeout = limits.getTimeout();
            this.timeoutNanos = timeout == null ? 0L : nanos(timeout);
        }

        /**
         * Runs the checks of one turn, in order: a stored caller failure, an overflow, the token, an interrupt and
         * the deadline. A buffered call has no deadline once the child has exited.
         */
        void check(boolean exited) {
            checkFailure();
            OcxOutputTooLargeException over = overflow();
            if (over != null) {
                tree.kill();
                throw over;
            }
            if (cancel != null && cancel.isCancelled()) {
                terminate();
                throw new OcxCancelledException(command, null);
            }
            if (Thread.interrupted()) {
                terminate();
                Thread.currentThread().interrupt();
                throw new OcxCancelledException(command, null);
            }
            if (timeout != null && (failure != null || !exited) && System.nanoTime() - startedAt >= timeoutNanos) {
                terminate();
                throw new OcxTimedOutException(timeout, command);
            }
        }

        /**
         * Runs the ladder. A stream call closes the stdout gate first, so a head the pump still holds is dropped and
         * not written when the killed child's end of stream settles it.
         */
        private void terminate() {
            if (heldStdout != null) {
                heldStdout.retire();
            }
            tree.terminate(graceNanos);
        }

        /** Ends the call with the exception a caller stream threw; an {@link Error} is thrown as it is. */
        void checkFailure() {
            Throwable stored = failure == null ? null : failure.get();
            if (stored == null) {
                return;
            }
            terminate();
            if (stored instanceof Error error) {
                throw error;
            }
            throw new OcxSpawnException("a caller stream failed", command, stored);
        }

        /** The exception for the stream that passed its limit, or null; a stream call has no limit. */
        @Nullable OcxOutputTooLargeException overflow() {
            if (stdout != null && stdout.isOverflow()) {
                return new OcxOutputTooLargeException("stdout", limits.getMaxStdout(), command);
            }
            if (stderr != null && stderr.isOverflow()) {
                return new OcxOutputTooLargeException("stderr", limits.getMaxStderr(), command);
            }
            return null;
        }

        /** Waits one turn for the child to exit; true when it has. */
        boolean waitTurn() {
            try {
                return process.waitFor(POLL_MILLIS, java.util.concurrent.TimeUnit.MILLISECONDS);
            } catch (InterruptedException interrupted) {
                throw cancelled(interrupted);
            }
        }

        /** Sleeps one turn, for the wait after the child has exited. */
        void pause() {
            try {
                Thread.sleep(POLL_MILLIS);
            } catch (InterruptedException interrupted) {
                throw cancelled(interrupted);
            }
        }

        /** Runs the ladder for an interrupt, sets the flag again and returns the exception to throw. */
        private OcxCancelledException cancelled(InterruptedException interrupted) {
            terminate();
            Thread.currentThread().interrupt();
            return new OcxCancelledException(command, interrupted);
        }
    }
}
