// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * One daemon thread that moves bytes between a child pipe and a caller stream in a stream call. An output pump
 * writes 8 KiB chunks; the stdout pump first holds back what could still be one whole error document, so a failed
 * call reaches the caller as an exception, not as bytes. The input pump copies the caller's stream, or a secret, to
 * the child's stdin and is the only code that closes it.
 *
 * <p>Only a pump touches a caller stream, behind a gate ({@link #IDLE}, {@link #BUSY}, {@link #DONE}) moved by
 * compare-and-set around every call into it. Once the call has ended no {@code write}, {@code flush} or
 * {@code read} starts; one in progress may finish, and its result is dropped.
 */
final class Pump {

    /** The gate value between two calls into the caller's stream. */
    static final int IDLE = 0;

    /** The gate value while a call into the caller's stream is in progress. */
    static final int BUSY = 1;

    /** The gate value once the stream call is over; no further call into the caller's stream starts. */
    static final int DONE = 2;

    /** The size of one read. */
    private static final int CHUNK = 8192;

    /** The most bytes held back, one more releases them. */
    private static final int HEAD_LIMIT = 65_536;

    /** A call into the caller's stream, run behind the gate. */
    @FunctionalInterface
    private interface CallerCall {
        /**
         * Runs the call.
         *
         * @throws java.io.IOException when the caller's stream fails
         */
        void run() throws java.io.IOException;
    }

    private final java.util.concurrent.atomic.AtomicInteger gate = new java.util.concurrent.atomic.AtomicInteger(IDLE);
    private final java.util.concurrent.atomic.AtomicReference<@Nullable Throwable> failure;
    private final @Nullable Process process;
    private final @Nullable String command;
    private final boolean holdHead;
    private volatile boolean ended;
    private volatile boolean exited;
    private volatile long exitedAt;
    private volatile boolean reading;
    private volatile long readStart;
    private volatile long waited;
    private volatile sh.ocx.sdk.types.@Nullable ErrorDocument held;
    private boolean muted;

    private Pump(
            java.util.concurrent.atomic.AtomicReference<@Nullable Throwable> failure,
            @Nullable Process process,
            @Nullable String command,
            boolean holdHead) {
        this.failure = failure;
        this.process = process;
        this.command = command;
        this.holdHead = holdHead;
    }

    /**
     * Starts the pump of one output pipe of the child.
     *
     * @param thread the name of the thread
     * @param process the child
     * @param pipe the child's stdout or stderr
     * @param caller the caller's stream, which is never closed
     * @param holdHead whether to hold back a possible error document; true for stdout only
     * @param command the command words of the call, which a withheld error document must name
     * @param failure the cell that keeps the first failure of a caller stream
     * @return the running pump
     */
    static Pump output(
            String thread,
            Process process,
            java.io.InputStream pipe,
            java.io.OutputStream caller,
            boolean holdHead,
            String command,
            java.util.concurrent.atomic.AtomicReference<@Nullable Throwable> failure) {
        Pump pump = new Pump(failure, process, command, holdHead);
        var unused = process.onExit().thenRun(pump::markExited);
        start(thread, () -> pump.pumpOutput(pipe, caller));
        return pump;
    }

    /**
     * Starts the pump of the child's stdin.
     *
     * @param thread the name of the thread
     * @param caller the caller's stream to copy, or null when a secret is written instead
     * @param secret the bytes to write, or null when the caller's stream is copied
     * @param pipe the child's stdin, which this pump closes
     * @param failure the cell that keeps the first failure of a caller stream
     * @return the running pump
     */
    static Pump input(
            String thread,
            java.io.@Nullable InputStream caller,
            @Nullable Secret secret,
            java.io.OutputStream pipe,
            java.util.concurrent.atomic.AtomicReference<@Nullable Throwable> failure) {
        Pump pump = new Pump(failure, null, null, false);
        start(thread, () -> pump.pumpInput(caller, secret, pipe));
        return pump;
    }

    private static void start(String name, Runnable body) {
        Thread thread = new Thread(body, name);
        thread.setDaemon(true);
        thread.start();
    }

    /**
     * Tells whether the pump has finished.
     *
     * @return true once the pump has read to the end, failed or been told to stop
     */
    boolean isEnded() {
        return ended;
    }

    /**
     * Returns the time this pump waited for its pipe after the child exited, without the time spent in the caller's
     * stream.
     *
     * @return nanoseconds, including a read that is still in progress
     */
    long exitWaitNanos() {
        long total = waited;
        if (reading && exited) {
            total += since(Math.max(readStart, exitedAt));
        }
        return total;
    }

    /**
     * Returns the error document this pump withheld.
     *
     * @return the document, or null when nothing was withheld
     */
    sh.ocx.sdk.types.@Nullable ErrorDocument heldDocument() {
        return held;
    }

    /**
     * Ends the pump's right to touch the caller's stream.
     *
     * @return the gate value before the change; {@link #BUSY} marks a call that may still finish later
     */
    int retire() {
        return gate.getAndSet(DONE);
    }

    private void markExited() {
        exitedAt = System.nanoTime();
        exited = true;
    }

    private static long since(long start) {
        return Math.max(0L, System.nanoTime() - start);
    }

    /**
     * Runs one call into the caller's stream behind the gate.
     *
     * @return false when the call did not run or failed, after which the pump touches the stream no more
     */
    private boolean guarded(CallerCall call) {
        if (muted || !gate.compareAndSet(IDLE, BUSY)) {
            muted = true;
            return false;
        }
        try {
            call.run();
        } catch (java.io.IOException | RuntimeException | Error thrown) {
            failure.compareAndSet(null, thrown);
            muted = true;
        }
        if (!gate.compareAndSet(BUSY, IDLE)) {
            muted = true;
        }
        return !muted;
    }

    /** Reads {@code pipe} to its end, writing to {@code caller} once the head is released. */
    private void pumpOutput(java.io.InputStream pipe, java.io.OutputStream caller) {
        byte[] chunk = new byte[CHUNK];
        HeadScanner scanner = new HeadScanner();
        byte[] head = new byte[holdHead ? HEAD_LIMIT + 1 : 0];
        int headLength = 0;
        boolean open = !holdHead;
        try {
            while (true) {
                int count = readPipe(pipe, chunk);
                if (count < 0) {
                    break;
                }
                int from = 0;
                while (!open && from < count) {
                    byte next = chunk[from];
                    head[headLength++] = next;
                    from++;
                    scanner.feed(next);
                    if (scanner.isReleased()) {
                        open = true;
                        passOn(caller, head, headLength);
                        headLength = 0;
                    }
                }
                if (open && from < count) {
                    passOn(caller, chunk, from, count);
                }
            }
            if (!open && headLength > 0) {
                settle(caller, head, headLength);
            }
        } finally {
            ended = true;
        }
    }

    /** Reads one chunk and adds the wait after the exit to the sum; negative at end of stream. */
    private int readPipe(java.io.InputStream pipe, byte[] chunk) {
        long begin = System.nanoTime();
        readStart = begin;
        reading = true;
        try {
            return pipe.read(chunk);
        } catch (java.io.IOException closed) {
            // A kill closes the pipe under the read, which is the end of the stream.
            return -1;
        } finally {
            reading = false;
            if (exited) {
                long before = waited;
                waited = before + since(Math.max(begin, exitedAt));
            }
        }
    }

    private void passOn(java.io.OutputStream caller, byte[] bytes, int length) {
        passOn(caller, bytes, 0, length);
    }

    /** Writes {@code bytes[from, to)} and flushes, unless the stream is muted or the call is over. */
    private void passOn(java.io.OutputStream caller, byte[] bytes, int from, int to) {
        if (guarded(() -> caller.write(bytes, from, to - from))) {
            guarded(caller::flush);
        }
    }

    /**
     * Decides what the held bytes were, at the end of the stream.
     *
     * <p>The child's exit status settles it: a zero exit releases them, and a non-zero exit withholds them when they
     * decode as this call's own error document.
     */
    private void settle(java.io.OutputStream caller, byte[] head, int length) {
        int status;
        try {
            status = java.util.Objects.requireNonNull(process, "an output pump has a process").waitFor();
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            passOn(caller, head, length);
            return;
        }
        if (status != 0) {
            try {
                sh.ocx.sdk.types.ErrorDocument document = Roots.ERROR_DOCUMENT.decode(
                        sh.ocx.sdk.json.Json.parseUtf8(java.util.Arrays.copyOf(head, length)));
                if (document.getCommand().equals(command) && document.getExitCode().getValue() == status) {
                    held = document;
                    return;
                }
            } catch (sh.ocx.sdk.json.JsonException | OcxException notADocument) {
                // The head is the tool's own output when it does not read as this command's error document.
            }
        }
        passOn(caller, head, length);
    }

    /** Copies the caller's stream, or the secret, to the child's stdin and closes it. */
    private void pumpInput(java.io.@Nullable InputStream caller, @Nullable Secret secret, java.io.OutputStream pipe) {
        try {
            if (secret != null) {
                byte[] bytes = secret.toBytes();
                try {
                    pipe.write(bytes);
                    pipe.flush();
                } finally {
                    java.util.Arrays.fill(bytes, (byte) 0);
                }
            } else if (caller != null) {
                copy(caller, pipe);
            }
        } catch (java.io.IOException gone) {
            // The child may exit without reading its stdin; its exit status is what reports that.
        } finally {
            try {
                pipe.close();
            } catch (java.io.IOException gone) {
                // Nothing is left to deliver to a child that has closed its stdin.
            }
            ended = true;
        }
    }

    /** Copies {@code source} to {@code pipe} until the end of {@code source}, a failure or the end of the call. */
    private void copy(java.io.InputStream source, java.io.OutputStream pipe) throws java.io.IOException {
        byte[] chunk = new byte[CHUNK];
        while (true) {
            if (!gate.compareAndSet(IDLE, BUSY)) {
                return;
            }
            int count;
            try {
                count = source.read(chunk);
            } catch (java.io.IOException | RuntimeException | Error thrown) {
                failure.compareAndSet(null, thrown);
                gate.compareAndSet(BUSY, IDLE);
                return;
            }
            if (!gate.compareAndSet(BUSY, IDLE) || count < 0) {
                return;
            }
            if (count > 0) {
                pipe.write(chunk, 0, count);
                pipe.flush();
            }
        }
    }

    /**
     * Finds out, one byte at a time and without a parser, whether the bytes so far can still be one whole JSON
     * object followed only by whitespace.
     *
     * <p>The states are {@code LEAD} (whitespace before the object), {@code OBJECT}, {@code TRAIL} (whitespace after
     * it) and {@code RELEASED}. Malformed JSON at worst releases early or holds up to the bound, and the strict decode
     * of the whole head decides what it was.
     */
    static final class HeadScanner {

        private enum State {
            LEAD,
            OBJECT,
            TRAIL,
            RELEASED
        }

        private State state = State.LEAD;
        private int depth;
        private boolean inString;
        private boolean escaped;
        private int fed;

        /** Creates a scanner that has seen no byte. */
        HeadScanner() {}

        /**
         * Feeds the next byte.
         *
         * @param next the byte; one of a multi-byte UTF-8 character is 0x80 or above and never structural
         */
        void feed(byte next) {
            if (state == State.RELEASED) {
                return;
            }
            fed++;
            if (fed > HEAD_LIMIT) {
                state = State.RELEASED;
            } else if (state == State.LEAD) {
                if (next == '{') {
                    state = State.OBJECT;
                    depth = 1;
                } else if (!whitespace(next)) {
                    state = State.RELEASED;
                }
            } else if (state == State.OBJECT) {
                inObject(next);
            } else if (!whitespace(next)) {
                state = State.RELEASED;
            }
        }

        /**
         * Tells whether the bytes held so far must be written out.
         *
         * @return true once released; it never turns false again
         */
        boolean isReleased() {
            return state == State.RELEASED;
        }

        private void inObject(byte next) {
            if (inString) {
                if (escaped) {
                    escaped = false;
                } else if (next == '\\') {
                    escaped = true;
                } else if (next == '"') {
                    inString = false;
                }
            } else if (next == '"') {
                inString = true;
            } else if (next == '{' || next == '[') {
                depth++;
            } else if (next == '}' || next == ']') {
                depth--;
                if (depth == 0) {
                    state = State.TRAIL;
                }
            }
        }

        private static boolean whitespace(byte next) {
            return next == ' ' || next == '\t' || next == '\n' || next == '\r';
        }
    }
}
