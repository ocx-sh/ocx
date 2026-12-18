// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

/**
 * Starts the child process of one call.
 *
 * <p>The seam between the call logic and the operating system: a test in this package hands the client a launcher
 * that starts a stand-in program instead of the real binary.
 */
interface Launcher {

    /**
     * Starts a process whose environment is exactly the given pairs.
     *
     * @param argv the binary, then its arguments
     * @param environment every variable the child sees, in order
     * @param stdinPipe whether the child's standard input is a pipe; otherwise it reads end of file at once
     * @return the started process, with stdout and stderr as pipes
     * @throws java.io.IOException when the process cannot start
     */
    Process start(
            java.util.List<String> argv,
            java.util.List<java.util.Map.Entry<String, String>> environment,
            boolean stdinPipe)
            throws java.io.IOException;

    /**
     * Starts a process like {@link #start(java.util.List, java.util.List, boolean)} in the given directory. A
     * launcher that cannot start a child elsewhere keeps this default, which refuses.
     *
     * @param argv the binary, then its arguments
     * @param environment every variable the child sees, in order
     * @param stdinPipe whether the child's standard input is a pipe; otherwise it reads end of file at once
     * @param directory the working directory of the child
     * @return the started process, with stdout and stderr as pipes
     * @throws java.io.IOException when the process cannot start, or the directory is not a directory
     */
    default Process start(
            java.util.List<String> argv,
            java.util.List<java.util.Map.Entry<String, String>> environment,
            boolean stdinPipe,
            java.nio.file.Path directory)
            throws java.io.IOException {
        throw new java.io.IOException("this launcher cannot set a working directory");
    }
}
