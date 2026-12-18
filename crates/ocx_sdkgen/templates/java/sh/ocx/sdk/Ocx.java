// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * One <code>ocx</code> binary and how to run it: one method per command, its report decoded into a type.
 *
 * <p>A client is immutable and safe to share between threads. Every <code>with</code> method returns a copy that
 * shares the cached {@link #handshake()} with its origin, because the handshake depends on the binary alone.
 */
public final class Ocx {
    private static final boolean WINDOWS =
            System.getProperty("os.name", "").toLowerCase(java.util.Locale.ROOT).startsWith("windows");

    private final java.nio.file.Path binary;
    private final Launcher launcher;
    private final GlobalOptions globals;
    private final java.util.List<java.util.Map.Entry<String, @Nullable String>> environment;
    private final java.util.Set<String> redacted;
    private final Limits limits;
    private final @Nullable CancelToken cancel;
    private final @Nullable StderrHandler stderrHandler;
    private final java.nio.file.@Nullable Path workingDir;
    private final java.util.concurrent.atomic.AtomicReference<@Nullable Handshake> handshake;

    Ocx(java.nio.file.Path binary, Launcher launcher) {
        this(
                binary,
                launcher,
                new GlobalOptions(),
                java.util.List.of(),
                java.util.Set.of(),
                Limits.defaults(),
                null,
                null,
                null,
                new java.util.concurrent.atomic.AtomicReference<>());
    }

    private Ocx(
            java.nio.file.Path binary,
            Launcher launcher,
            GlobalOptions globals,
            java.util.List<java.util.Map.Entry<String, @Nullable String>> environment,
            java.util.Set<String> redacted,
            Limits limits,
            @Nullable CancelToken cancel,
            @Nullable StderrHandler stderrHandler,
            java.nio.file.@Nullable Path workingDir,
            java.util.concurrent.atomic.AtomicReference<@Nullable Handshake> handshake) {
        this.binary = binary;
        this.launcher = launcher;
        this.globals = globals;
        this.environment = environment;
        this.redacted = redacted;
        this.limits = limits;
        this.cancel = cancel;
        this.stderrHandler = stderrHandler;
        this.workingDir = workingDir;
        this.handshake = handshake;
    }

    /**
     * Uses the binary at <code>binary</code>, resolved to an absolute path now so that a later change of the
     * working directory cannot swap it. On Windows only a name ending in <code>.exe</code>, in any letter case,
     * is accepted, because the system runs a <code>.cmd</code> or <code>.bat</code> file through a shell.
     *
     * @param binary the path of the <code>ocx</code> binary
     * @return a client for that binary
     * @throws OcxInvalidArgumentException when a Windows name does not end in <code>.exe</code>
     * @throws OcxSpawnException when the path names no regular file
     */
    public static Ocx of(java.nio.file.Path binary) {
        java.nio.file.Path absolute = binary.toAbsolutePath();
        java.nio.file.Path name = absolute.getFileName();
        if (WINDOWS && (name == null || !name.toString().toLowerCase(java.util.Locale.ROOT).endsWith(".exe"))) {
            throw new OcxInvalidArgumentException("binary", "on Windows the ocx binary must be a file named *.exe");
        }
        if (!java.nio.file.Files.isRegularFile(absolute)) {
            throw new OcxSpawnException("the ocx binary is not a file: " + absolute, null, null);
        }
        return new Ocx(absolute, new ProcessLauncher());
    }

    /**
     * Finds the binary: the file <code>OCX_BINARY_PIN</code> names when it is not empty, else the first
     * <code>ocx</code> (<code>ocx.exe</code> on Windows) in an absolute <code>PATH</code> entry. A relative or
     * empty entry is skipped, because it would run a file planted in the working directory.
     *
     * @return a client for the binary found
     * @throws OcxBinaryNotFoundException when neither names a file
     */
    public static Ocx discover() {
        java.util.List<java.util.Map.Entry<String, String>> parent = ChildEnvironment.parent();
        String pin = lookup(parent, "OCX_BINARY_PIN", true);
        if (pin != null && !pin.isEmpty()) {
            return of(toPath(pin));
        }
        String path = lookup(parent, "PATH", WINDOWS);
        if (path != null) {
            String executable = WINDOWS ? "ocx.exe" : "ocx";
            for (String entry : path.split(java.util.regex.Pattern.quote(java.io.File.pathSeparator), -1)) {
                java.nio.file.Path candidate = candidateIn(entry, executable);
                if (candidate != null && java.nio.file.Files.isRegularFile(candidate)) {
                    return of(candidate);
                }
            }
        }
        throw new OcxBinaryNotFoundException(path == null ? "PATH (not set)" : path);
    }

    private static @Nullable String lookup(
            java.util.List<java.util.Map.Entry<String, String>> variables, String name, boolean ignoreCase) {
        for (java.util.Map.Entry<String, String> variable : variables) {
            if (ignoreCase ? variable.getKey().equalsIgnoreCase(name) : variable.getKey().equals(name)) {
                return variable.getValue();
            }
        }
        return null;
    }

    private static java.nio.file.Path toPath(String text) {
        try {
            return java.nio.file.Path.of(text);
        } catch (java.nio.file.InvalidPathException e) {
            throw new OcxInvalidArgumentException("OCX_BINARY_PIN", "the value is not a valid path: " + e.getReason());
        }
    }

    private static java.nio.file.@Nullable Path candidateIn(String directory, String executable) {
        if (directory.isEmpty()) {
            return null;
        }
        try {
            java.nio.file.Path parent = java.nio.file.Path.of(directory);
            return parent.isAbsolute() ? parent.resolve(executable) : null;
        } catch (java.nio.file.InvalidPathException e) {
            return null;
        }
    }

    /**
     * Sets a variable in the environment of every child, replacing an inherited one of the same name. A later call
     * for the same name replaces the value and clears the mark of {@link #withSecretEnv}.
     *
     * <p>{@link #toString()} hides the value only when <code>name</code> is a secret variable
     * <code>ocx</code> declares; use {@link #withSecretEnv} for a secret under any other name.
     *
     * @param name the variable name
     * @param value the value
     * @return a copy with the variable set
     * @throws OcxInvalidArgumentException when the name is empty or holds <code>=</code> or a NUL, or the value
     *     holds a NUL or cannot be encoded by the running JVM
     */
    public Ocx withEnv(String name, String value) {
        return withVariable(name, value, false);
    }

    /**
     * Sets a variable like {@link #withEnv} and marks it secret: {@link #toString()} prints its name and
     * <code>&lt;redacted&gt;</code> whatever the name is, and the child still gets the real value.
     *
     * @param name the variable name
     * @param value the value
     * @return a copy with the variable set
     * @throws OcxInvalidArgumentException as {@link #withEnv} does
     */
    public Ocx withSecretEnv(String name, String value) {
        return withVariable(name, value, true);
    }

    /**
     * Removes a variable from what every child inherits, such as a credential of this process that
     * <code>ocx</code> must not use. The last call for a name wins, so a later {@link #withEnv} sets it again.
     * On Windows the name matches in any letter case, and <code>SystemRoot</code> cannot be removed, because the
     * JDK puts it back. <code>OCX_BINARY_PIN</code> cannot be removed either: every child gets the path of the
     * binary this client runs.
     *
     * @param name the variable name
     * @return a copy that removes the variable
     * @throws OcxInvalidArgumentException when the name is empty or holds <code>=</code> or a NUL
     */
    public Ocx withoutEnv(String name) {
        return withVariable(name, null, false);
    }

    private Ocx withVariable(String name, @Nullable String value, boolean secret) {
        checkText("name", name, true);
        if (value != null) {
            checkText("value", value, false);
        }
        java.util.List<java.util.Map.Entry<String, @Nullable String>> next = new java.util.ArrayList<>();
        for (java.util.Map.Entry<String, @Nullable String> existing : environment) {
            if (!existing.getKey().equals(name)) {
                next.add(existing);
            }
        }
        next.add(new java.util.AbstractMap.SimpleImmutableEntry<String, @Nullable String>(name, value));
        java.util.Set<String> marks = new java.util.HashSet<>(redacted);
        if (secret) {
            marks.add(name);
        } else {
            marks.remove(name);
        }
        return new Ocx(
                binary,
                launcher,
                globals,
                java.util.List.copyOf(next),
                java.util.Set.copyOf(marks),
                limits,
                cancel,
                stderrHandler,
                workingDir,
                handshake);
    }

    private static void checkText(String what, String text, boolean isName) {
        if (isName && text.isEmpty()) {
            throw new OcxInvalidArgumentException(what, "an environment variable name must not be empty");
        }
        if (text.indexOf('\0') >= 0 || (isName && text.indexOf('=') >= 0)) {
            throw new OcxInvalidArgumentException(
                    what, "an environment variable " + what + " must not hold a NUL" + (isName ? " or `=`" : ""));
        }
        if (!WINDOWS) {
            java.nio.charset.Charset charset = jdkCharset();
            if (!charset.newEncoder().canEncode(text)) {
                throw new OcxInvalidArgumentException(
                        what,
                        "the " + what + " cannot be encoded as " + charset.name()
                                + ", the charset this JVM passes to a child; run the JVM under a UTF-8 locale");
            }
        }
    }

    private static java.nio.charset.Charset jdkCharset() {
        if (Runtime.version().feature() == 17) {
            return java.nio.charset.Charset.defaultCharset();
        }
        String name = System.getProperty("sun.jnu.encoding");
        if (name == null) {
            name = System.getProperty("native.encoding");
        }
        if (name == null) {
            return java.nio.charset.Charset.defaultCharset();
        }
        try {
            return java.nio.charset.Charset.forName(name);
        } catch (IllegalArgumentException e) {
            return java.nio.charset.Charset.defaultCharset();
        }
    }

    /**
     * Sets the options placed before every command.
     *
     * @param globals the global options
     * @return a copy that uses them
     */
    public Ocx withGlobals(GlobalOptions globals) {
        return new Ocx(
                binary, launcher, globals, environment, redacted, limits, cancel, stderrHandler, workingDir, handshake);
    }

    /**
     * Sets the output, time and grace limits of every call.
     *
     * @param limits the limits
     * @return a copy that uses them
     */
    public Ocx withLimits(Limits limits) {
        return new Ocx(
                binary, launcher, globals, environment, redacted, limits, cancel, stderrHandler, workingDir, handshake);
    }

    /**
     * Ends every call of the copy when <code>token</code> is cancelled.
     *
     * @param token the cancel token
     * @return a copy that watches it
     */
    public Ocx withCancel(CancelToken token) {
        return new Ocx(
                binary, launcher, globals, environment, redacted, limits, token, stderrHandler, workingDir, handshake);
    }

    /**
     * Calls <code>handler</code> with the command words and everything a process wrote to stderr, once for each
     * process that wrote some, whatever its exit code. The handler runs on the calling thread before the call
     * returns, and the version check before the first command is reported as <code>version</code>. A call that
     * was cancelled, timed out or passed an output limit reports nothing, and the child of a stream call writes
     * to the caller's stream instead. The bytes are the child's own: nothing in them is redacted.
     *
     * @param handler the handler
     * @return a copy that reports to it
     */
    public Ocx withStderrHandler(StderrHandler handler) {
        return new Ocx(binary, launcher, globals, environment, redacted, limits, cancel, handler, workingDir, handshake);
    }

    /**
     * Runs every child in <code>directory</code>, which is the working directory of <code>ocx</code> and of the
     * tool it runs. It does not change which <code>ocx.toml</code> is used when the project is given explicitly.
     * A relative path is made absolute now, against the working directory of this JVM, and nothing is checked
     * until a child starts. Without this call a child inherits the working directory of this JVM.
     *
     * @param directory the working directory of every child
     * @return a copy that starts its children there
     * @throws OcxSpawnException when a child starts and the directory does not exist or is not a directory
     */
    public Ocx withWorkingDir(java.nio.file.Path directory) {
        return new Ocx(
                binary,
                launcher,
                globals,
                environment,
                redacted,
                limits,
                cancel,
                stderrHandler,
                directory.toAbsolutePath(),
                handshake);
    }

    /**
     * The absolute path of the binary this client runs.
     *
     * @return the binary
     */
    public java.nio.file.Path getBinary() {
        return binary;
    }

    /**
     * Asks the binary for its version and contract (<code>ocx --format=json version</code>). The answer is kept
     * and shared by every copy of this client, so every command after the first reuses it. Two threads that race
     * may both ask once, and the first answer stored wins.
     *
     * @return the version and contract versions of the binary
     * @throws OcxUnsupportedException when the binary predates the contract
     * @throws OcxContractMismatchException when the binary reports another version of its own answer
     * @throws OcxException when running the binary or decoding its answer fails
     */
    public Handshake handshake() {
        Handshake cached = handshake.get();
        if (cached != null) {
            return cached;
        }
        Handshake fetched = fetchHandshake();
        if (handshake.compareAndSet(null, fetched)) {
            return fetched;
        }
        Handshake winner = handshake.get();
        return winner != null ? winner : fetched;
    }

    private Handshake fetchHandshake() {
        Argv argv = new Argv();
        argv.word("--format=json");
        argv.word("version");
        Raw done = execute("version", argv);
        if (!done.getExitCode().isSuccess()) {
            throw failure(done);
        }
        try {
            sh.ocx.sdk.json.JsonValue document = sh.ocx.sdk.json.Json.parseUtf8(done.getStdout());
            String version = "unknown";
            boolean hasContract = false;
            if (document instanceof sh.ocx.sdk.json.JsonObject object) {
                if (object.get("version") instanceof sh.ocx.sdk.json.JsonString text) {
                    version = text.value();
                }
                hasContract = object.get("contract") != null;
            }
            if (!hasContract) {
                throw new OcxUnsupportedException(version);
            }
            sh.ocx.sdk.types.VersionData data = Roots.VERSION_DATA.decode(document, "version");
            return new Handshake(data.getVersion(), data.getContract());
        } catch (sh.ocx.sdk.json.JsonException e) {
            throw new OcxDecodeException("version", e);
        }
    }

    /** The argv head of every command: the JSON format, the global options and the command words. */
    Argv argv(String... words) {
        Argv argv = new Argv();
        argv.word("--format=json");
        globals.push(argv);
        for (String word : words) {
            argv.word(word);
        }
        return argv;
    }

    /**
     * Refuses a command before it runs when the binary's contract version of the error document, of the command
     * or of an output root is not the one this SDK was generated for.
     */
    private void verify(String command, java.util.List<Root<?>> roots) {
        sh.ocx.sdk.types.ContractVersions versions = handshake().getContract();
        expect(
                "the error document of command `" + command + "`",
                command,
                Contract.errorsVersion(),
                versions.getErrors());
        expect(
                "command `" + command + "`",
                command,
                Contract.commandVersion(command),
                versions.getCommands().get(command));
        for (Root<?> root : roots) {
            String name = root.getName();
            expect(
                    "report `" + name + "` of command `" + command + "`",
                    command,
                    Contract.reportVersion(name),
                    versions.getReports().get(name));
        }
    }

    private static void expect(String subject, String command, int expected, @Nullable Long found) {
        if (found != null && found.longValue() == expected) {
            return;
        }
        int actual = found != null && found.longValue() >= 0 && found.longValue() <= Integer.MAX_VALUE
                ? found.intValue()
                : 0;
        throw new OcxContractMismatchException(subject, command, expected, actual);
    }

    private java.util.List<String> commandLine(Argv.Invocation invocation) {
        java.util.List<String> line = new java.util.ArrayList<>(invocation.arguments().size() + 1);
        line.add(binary.toString());
        line.addAll(invocation.arguments());
        return line;
    }

    private java.util.List<java.util.Map.Entry<String, String>> childEnvironment() {
        return ChildEnvironment.build(ChildEnvironment.parent(), environment, binary, WINDOWS);
    }

    /** The launcher of every child: the one given, started in the working directory when one is set. */
    private Launcher childLauncher() {
        java.nio.file.Path directory = workingDir;
        if (directory == null) {
            return launcher;
        }
        return (argv, env, stdinPipe) -> launcher.start(argv, env, stdinPipe, directory);
    }

    private Raw execute(String command, Argv argv) {
        Argv.Invocation invocation = argv.finish();
        Raw done = Spawn.run(
                childLauncher(),
                commandLine(invocation),
                childEnvironment(),
                invocation.stdin(),
                limits,
                cancel,
                command);
        StderrHandler handler = stderrHandler;
        if (handler != null) {
            byte[] stderr = done.getStderr();
            if (stderr.length > 0) {
                handler.accept(command, stderr);
            }
        }
        return done;
    }

    /** A command that prints one report and exits 0. */
    <T extends sh.ocx.sdk.types.Model> T call(String command, Root<T> root, Argv argv) {
        verify(command, java.util.List.of(root));
        Raw done = execute(command, argv);
        if (done.getExitCode().isSuccess()) {
            return done.decode(root);
        }
        throw failure(done);
    }

    /** A command that can print its report and still exit non-zero. */
    <T extends sh.ocx.sdk.types.Model> Outcome<T> callOutcome(String command, Root<T> root, Argv argv) {
        verify(command, java.util.List.of(root));
        return execute(command, argv).toOutcome(root);
    }

    /** A command that prints nothing on success. */
    void callEmpty(String command, Argv argv) {
        verify(command, java.util.List.of());
        Raw done = execute(command, argv);
        if (!done.getExitCode().isSuccess()) {
            throw failure(done);
        }
    }

    /**
     * A command whose stdout the caller interprets. A non-zero exit is an error unless stdout is one of
     * <code>roots</code>, which the caller's decode then reads as a failed outcome.
     */
    Raw callRaw(String command, java.util.List<Root<?>> roots, Argv argv) {
        verify(command, roots);
        Raw done = execute(command, argv);
        if (done.getExitCode().isSuccess()) {
            return done;
        }
        if (parseErrorDocument(command, done.getStdout()) == null && decodesAsAny(roots, done.getStdout())) {
            return done;
        }
        throw failure(done);
    }

    /** A command that can run another program, which then owns stdout and the exit; the roots are none. */
    Raw callPassthrough(String command, Argv argv) {
        return callPassthrough(command, java.util.List.of(), argv);
    }

    /**
     * A command that can run another program, which then owns stdout and the exit. Any exit is returned, except
     * stdout that strictly decodes as the error document of this <code>command</code>.
     */
    Raw callPassthrough(String command, java.util.List<Root<?>> roots, Argv argv) {
        verify(command, roots);
        Raw done = execute(command, argv);
        if (!done.getExitCode().isSuccess()) {
            sh.ocx.sdk.types.ErrorDocument own = ownErrorDocument(command, done.getStdout());
            if (own != null) {
                throw OcxFailedException.of(own);
            }
        }
        return done;
    }

    /**
     * A stream call of a passthrough command: the child's stdin, stdout and stderr go through the caller's
     * streams. It never retries, because a caller stream cannot be replayed, and no output limit applies.
     */
    Streamed callStream(String command, java.util.List<Root<?>> roots, Argv argv, Stdio stdio) {
        verify(command, roots);
        Argv.Invocation invocation = argv.finish();
        Secret secret = invocation.stdin();
        if (secret != null && stdio.stdin() != null) {
            throw new OcxInvalidArgumentException(
                    "stdin",
                    "the arguments send a secret on stdin and the Stdio supplies a stdin as well; give the child"
                            + " one of them");
        }
        return Spawn.stream(
                childLauncher(), commandLine(invocation), childEnvironment(), secret, stdio, limits, cancel, command);
    }

    /** The error a non-zero exit becomes: the error document when stdout is one, the bare exit otherwise. */
    private static OcxException failure(Raw done) {
        sh.ocx.sdk.types.ErrorDocument document = parseErrorDocument(done.getCommand(), done.getStdout());
        if (document != null) {
            return OcxFailedException.of(document);
        }
        long value = done.getExitCode().getValue();
        Integer status = value >= Integer.MIN_VALUE && value <= Integer.MAX_VALUE ? Integer.valueOf((int) value) : null;
        return new OcxExitedException(status, done.getStderr(), done.getCommand());
    }

    /**
     * The error document stdout holds, or null when stdout is not one at all.
     *
     * @throws OcxContractMismatchException when it is one of another version
     * @throws OcxDecodeException when it names the error document's keys but does not decode
     */
    private static sh.ocx.sdk.types.@Nullable ErrorDocument parseErrorDocument(String command, byte[] stdout) {
        sh.ocx.sdk.json.JsonValue document;
        try {
            document = sh.ocx.sdk.json.Json.parseUtf8(stdout);
        } catch (sh.ocx.sdk.json.JsonException e) {
            return null;
        }
        if (!(document instanceof sh.ocx.sdk.json.JsonObject object)
                || object.get("command") == null
                || object.get("exit_code") == null
                || object.get("error") == null) {
            return null;
        }
        try {
            return Roots.ERROR_DOCUMENT.decode(document, command);
        } catch (sh.ocx.sdk.json.JsonException e) {
            throw new OcxDecodeException(command, e);
        }
    }

    /** The error document stdout is for this command; null for anything else, which a child may print. */
    private static sh.ocx.sdk.types.@Nullable ErrorDocument ownErrorDocument(String command, byte[] stdout) {
        try {
            sh.ocx.sdk.types.ErrorDocument document =
                    Roots.ERROR_DOCUMENT.decode(sh.ocx.sdk.json.Json.parseUtf8(stdout));
            return document.getCommand().equals(command) ? document : null;
        } catch (sh.ocx.sdk.json.JsonException | OcxException e) {
            return null;
        }
    }

    private static boolean decodesAsAny(java.util.List<Root<?>> roots, byte[] stdout) {
        sh.ocx.sdk.json.JsonValue document;
        try {
            document = sh.ocx.sdk.json.Json.parseUtf8(stdout);
        } catch (sh.ocx.sdk.json.JsonException e) {
            return false;
        }
        for (Root<?> root : roots) {
            if (decodes(root, document)) {
                return true;
            }
        }
        return false;
    }

    private static boolean decodes(Root<?> root, sh.ocx.sdk.json.JsonValue document) {
        try {
            root.decode(document);
            return true;
        } catch (sh.ocx.sdk.json.JsonException | OcxException e) {
            return false;
        }
    }

    /**
     * The binary, the global options and the caller's environment. A value shows as <code>&lt;redacted&gt;</code>
     * when {@link #withSecretEnv} marked it or {@link PublicEnv#isSecret} holds for its name. A {@link #withEnv}
     * value under any other name shows verbatim, so this form is for debugging and never a log line.
     */
    @Override
    public String toString() {
        StringBuilder text = new StringBuilder("Ocx{binary=")
                .append(binary)
                .append(", globals=")
                .append(globals)
                .append(", environment=[");
        String separator = "";
        for (java.util.Map.Entry<String, @Nullable String> variable : environment) {
            String name = variable.getKey();
            String value = variable.getValue();
            String shown;
            if (value == null) {
                shown = "<removed>";
            } else if (redacted.contains(name) || PublicEnv.isSecret(name)) {
                shown = "<redacted>";
            } else {
                shown = value;
            }
            text.append(separator).append(name).append('=').append(shown);
            separator = ", ";
        }
        return text.append("]}").toString();
    }

    // sdkgen:commands
}
