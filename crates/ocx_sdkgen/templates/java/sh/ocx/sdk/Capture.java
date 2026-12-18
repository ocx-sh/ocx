// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * Reads one pipe of a buffered call into memory, up to a limit.
 *
 * <p>A daemon thread reads 8 KiB chunks, so a child that writes more than the limit never makes the SDK hold more
 * than the limit plus one chunk. One byte beyond the limit sets the overflow flag and stops the read.
 */
final class Capture {

    /** The size of one read. */
    private static final int CHUNK = 8192;

    /** The largest buffer a Java array can hold. */
    private static final long MAX_BUFFER = Integer.MAX_VALUE - 8L;

    private final java.io.InputStream pipe;
    private final long limit;
    private final java.io.ByteArrayOutputStream buffer = new java.io.ByteArrayOutputStream();
    private volatile boolean overflow;
    private volatile boolean ended;

    private Capture(java.io.InputStream pipe, long limit) {
        this.pipe = pipe;
        // shortcut: a limit above the largest Java array counts as that size, because no buffer holds more.
        this.limit = Math.min(limit, MAX_BUFFER);
    }

    /**
     * Starts a daemon thread that reads {@code pipe}.
     *
     * @param thread the name of the thread
     * @param pipe the pipe to read
     * @param limit the most bytes to keep
     * @return the running reader
     */
    static Capture start(String thread, java.io.InputStream pipe, long limit) {
        Capture capture = new Capture(pipe, limit);
        Thread reader = new Thread(capture::read, thread);
        reader.setDaemon(true);
        reader.start();
        return capture;
    }

    /** Reads until end of stream, a failed read or the limit. */
    private void read() {
        byte[] chunk = new byte[CHUNK];
        try {
            while (true) {
                int count = pipe.read(chunk);
                if (count < 0) {
                    break;
                }
                if (buffer.size() + (long) count > limit) {
                    overflow = true;
                    break;
                }
                buffer.write(chunk, 0, count);
            }
        } catch (java.io.IOException closed) {
            // A kill closes the pipe under the read; what arrived before is all there is.
        } finally {
            ended = true;
        }
    }

    /**
     * Tells whether the reader has finished.
     *
     * @return true after end of stream, a failed read or an overflow
     */
    boolean isEnded() {
        return ended;
    }

    /**
     * Tells whether the child wrote more than the limit.
     *
     * @return true when one byte beyond the limit arrived
     */
    boolean isOverflow() {
        return overflow;
    }

    /**
     * Returns what was read.
     *
     * @return a copy of the bytes kept so far
     */
    byte[] bytes() {
        return buffer.toByteArray();
    }
}
