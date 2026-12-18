// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * The launcher of a real call, and the only place that builds a {@link ProcessBuilder}.
 *
 * <p>It starts from the parent's environment the JDK already holds and changes only what differs. On Unix the JDK
 * keeps each inherited variable as the bytes the parent held, and a value put back through a string would be
 * re-encoded with the JDK's charset, so clearing and refilling the map would damage a value that is not text in
 * that charset.
 */
final class ProcessLauncher implements Launcher {

    /** Creates the launcher of a real call. */
    ProcessLauncher() {}

    @Override
    public Process start(
            java.util.List<String> argv,
            java.util.List<java.util.Map.Entry<String, String>> environment,
            boolean stdinPipe)
            throws java.io.IOException {
        return start(argv, environment, stdinPipe, null);
    }

    @Override
    public Process start(
            java.util.List<String> argv,
            java.util.List<java.util.Map.Entry<String, String>> environment,
            boolean stdinPipe,
            java.nio.file.@Nullable Path directory)
            throws java.io.IOException {
        ProcessBuilder builder = new ProcessBuilder(argv);
        if (directory != null) {
            builder.directory(directory.toFile());
        }
        java.util.Map<String, String> target = builder.environment();
        java.util.Set<String> wanted = new java.util.HashSet<>();
        for (java.util.Map.Entry<String, String> pair : environment) {
            wanted.add(pair.getKey());
        }
        java.util.List<String> absent = new java.util.ArrayList<>();
        for (String name : target.keySet()) {
            if (!wanted.contains(name)) {
                absent.add(name);
            }
        }
        for (String name : absent) {
            target.remove(name);
        }
        for (java.util.Map.Entry<String, String> pair : environment) {
            if (!pair.getValue().equals(target.get(pair.getKey()))) {
                target.put(pair.getKey(), pair.getValue());
            }
        }
        if (!stdinPipe) {
            builder.redirectInput(ProcessBuilder.Redirect.from(new java.io.File(nullDevice())));
        }
        return builder.start();
    }

    /** The file that reads as empty on this operating system. */
    private static String nullDevice() {
        String system = System.getProperty("os.name", "");
        return system.regionMatches(true, 0, "Windows", 0, 7) ? "NUL" : "/dev/null";
    }
}
