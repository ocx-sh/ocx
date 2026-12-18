// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * Builds argv from typed values. The first refused argument is kept and surfaces from {@link #finish()}, so
 * the argument list of a command reads straight down without a check per line.
 *
 * <p>A refused value is never stored. Every token is one list entry and never joined into a shell string.
 */
final class Argv {
    /** Whether a flag, positional or operand must hold at least one value. */
    enum Presence {
        /** The argument may be absent. */
        OPTIONAL,
        /** The argument must hold at least one value. */
        REQUIRED
    }

    /** Whether a positional may start with a hyphen. */
    enum Hyphen {
        /** An empty positional, or one starting with a hyphen, is refused. */
        REFUSE,
        /** The positional passes unchanged. */
        ALLOW
    }

    /**
     * The argv and stdin a command needs, ready to spawn.
     *
     * @param arguments everything after the binary
     * @param stdin the bytes to send on stdin, or null for none
     */
    record Invocation(java.util.List<String> arguments, @Nullable Secret stdin) {}

    private static final boolean WINDOWS =
            System.getProperty("os.name", "").toLowerCase(java.util.Locale.ROOT).startsWith("windows");

    /** The charset that decides whether the JDK can pass a token on to the child unchanged. */
    private static final java.nio.charset.Charset TOKEN_CHARSET = tokenCharset();

    private final java.util.List<String> arguments = new java.util.ArrayList<>();
    private final java.util.List<String> positionals = new java.util.ArrayList<>();
    private final java.util.List<String> operands = new java.util.ArrayList<>();
    private @Nullable Secret stdin;
    private @Nullable String refusedArg;
    private @Nullable String refusedReason;

    Argv() {
        // The state lives in the field initialisers.
    }

    /** A bare token: a command word or an option the SDK itself sets. */
    void word(String word) {
        arguments.add(word);
    }

    /** The flag <code>--longName</code> when <code>enabled</code>, nothing otherwise. */
    void switchFlag(String longName, boolean enabled) {
        if (enabled) {
            arguments.add("--" + longName);
        }
    }

    /**
     * One <code>--long=value</code> token per value, so a value that starts with a hyphen is never read as
     * an option; an empty value passes as <code>--long=</code>. A non-empty <code>choices</code> lists the
     * only values <code>ocx</code> accepts.
     */
    void flag(String longName, java.util.List<String> values, Presence presence, java.util.List<String> choices) {
        boolean seen = false;
        for (String value : values) {
            seen = true;
            if (!choices.isEmpty() && !choices.contains(value)) {
                refuse(longName, "not one of the accepted values");
                continue;
            }
            String token = "--" + longName + "=" + value;
            if (accepts(longName, token)) {
                arguments.add(token);
            }
        }
        require(longName, presence, seen);
    }

    /** A flag whose value <code>ocx</code> reads from stdin: the flag goes in argv, the value never does. */
    void secret(String longName, @Nullable Secret value) {
        if (value == null) {
            return;
        }
        if (stdin != null) {
            refuse(longName, "only one value can be sent on stdin");
            return;
        }
        arguments.add("--" + longName);
        stdin = value;
    }

    /** Positional values, placed after every flag. One that starts with a hyphen is refused unless allowed. */
    void positional(String id, java.util.List<String> values, Presence presence, Hyphen hyphen) {
        boolean seen = false;
        for (String value : values) {
            seen = true;
            // An empty identifier or name is never valid; a free-form value passes unchanged.
            if (hyphen == Hyphen.REFUSE && value.isEmpty()) {
                refuse(id, "empty");
                continue;
            }
            if (hyphen == Hyphen.REFUSE && value.startsWith("-")) {
                refuse(id, "starts with `-`");
                continue;
            }
            if (accepts(id, value)) {
                positionals.add(value);
            }
        }
        require(id, presence, seen);
    }

    /** Ends the positionals read so far with <code>--</code>, so the next ones are data. */
    void terminator() {
        positionals.add("--");
    }

    /** Operands after the <code>--</code> terminator, where a leading hyphen is data. */
    void operand(String id, java.util.List<String> values, Presence presence) {
        boolean seen = false;
        for (String value : values) {
            seen = true;
            if (accepts(id, value)) {
                operands.add(value);
            }
        }
        require(id, presence, seen);
    }

    /**
     * The invocation the pushed values stand for.
     *
     * @throws OcxInvalidArgumentException for the first argument that was refused
     */
    Invocation finish() {
        String arg = refusedArg;
        String reason = refusedReason;
        if (arg != null && reason != null) {
            throw new OcxInvalidArgumentException(arg, reason);
        }
        return new Invocation(tokens(), stdin);
    }

    /**
     * What {@link #finish()} would assemble: arguments, then positionals, then <code>--</code> and the
     * operands when an operand exists. It checks no refusal and never throws.
     */
    java.util.List<String> tokens() {
        java.util.List<String> all = new java.util.ArrayList<>(arguments);
        all.addAll(positionals);
        if (!operands.isEmpty()) {
            all.add("--");
            all.addAll(operands);
        }
        return java.util.List.copyOf(all);
    }

    /**
     * The log rendering of a command: the words, then what <code>push</code> adds, joined by one space. A
     * token that is empty or holds whitespace, a double quote or a backslash is written as a JSON string.
     * A stdin secret shows as its bare flag, and a refused value is absent.
     */
    static String render(java.util.function.Consumer<Argv> push, String... words) {
        Argv argv = new Argv();
        for (String word : words) {
            argv.word(word);
        }
        push.accept(argv);
        StringBuilder text = new StringBuilder();
        for (String token : argv.tokens()) {
            if (text.length() > 0) {
                text.append(' ');
            }
            text.append(needsQuotes(token) ? new sh.ocx.sdk.json.JsonString(token).toString() : token);
        }
        return text.toString();
    }

    private static boolean needsQuotes(String token) {
        if (token.isEmpty()) {
            return true;
        }
        for (int i = 0; i < token.length(); i++) {
            char c = token.charAt(i);
            if (Character.isWhitespace(c) || c == '"' || c == '\\') {
                return true;
            }
        }
        return false;
    }

    /** True when the JDK would pass <code>token</code> on unchanged; otherwise the first refusal is kept. */
    private boolean accepts(String arg, String token) {
        if (token.indexOf(0) >= 0) {
            refuse(arg, "holds a NUL character");
            return false;
        }
        if (WINDOWS && token.indexOf('"') >= 0) {
            refuse(arg, "holds a double quote, which Windows would not pass on unchanged");
            return false;
        }
        if (!TOKEN_CHARSET.newEncoder().canEncode(token)) {
            refuse(
                    arg,
                    "cannot be encoded in " + TOKEN_CHARSET.name() + (WINDOWS ? "" : "; run the JVM under a UTF-8 locale"));
            return false;
        }
        return true;
    }

    private void require(String arg, Presence presence, boolean seen) {
        if (presence == Presence.REQUIRED && !seen) {
            refuse(arg, "required");
        }
    }

    private void refuse(String arg, String reason) {
        if (refusedArg == null) {
            refusedArg = arg;
            refusedReason = reason;
        }
    }

    /**
     * Windows hands a token to the system as UTF-16. Elsewhere the JDK encodes it with the default charset
     * on JDK 17 and with the charset of the platform on later versions, and writes a question mark for what
     * that charset cannot hold.
     */
    private static java.nio.charset.Charset tokenCharset() {
        if (WINDOWS) {
            return java.nio.charset.StandardCharsets.UTF_16BE;
        }
        if (Runtime.version().feature() == 17) {
            return java.nio.charset.Charset.defaultCharset();
        }
        String name = System.getProperty("sun.jnu.encoding", System.getProperty("native.encoding"));
        if (name != null) {
            try {
                return java.nio.charset.Charset.forName(name);
            } catch (IllegalArgumentException e) {
                return java.nio.charset.Charset.defaultCharset();
            }
        }
        return java.nio.charset.Charset.defaultCharset();
    }
}
