// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk;

import org.jspecify.annotations.Nullable;

/**
 * What a command returns when its stdout is not one report: the output of a child program, or one of
 * several documents.
 *
 * <p>For a command that runs another program, the exit code is the exit of that program, unless
 * <code>ocx</code> refused the run with an error document, which is thrown instead.
 */
public final class Raw {
    private final sh.ocx.sdk.types.ExitCode exitCode;
    private final byte[] stdout;
    private final byte[] stderr;
    private final String command;

    /** Takes the arrays without a copy: the caller hands over ownership. */
    Raw(sh.ocx.sdk.types.ExitCode exitCode, byte[] stdout, byte[] stderr, String command) {
        this.exitCode = exitCode;
        this.stdout = stdout;
        this.stderr = stderr;
        this.command = command;
    }

    /**
     * The exit code of the process that ran.
     *
     * @return the exit code
     */
    public sh.ocx.sdk.types.ExitCode getExitCode() {
        return exitCode;
    }

    /**
     * The bytes the process wrote to stdout.
     *
     * @return a copy of the bytes
     */
    public byte[] getStdout() {
        return stdout.clone();
    }

    /**
     * The stdout as text.
     *
     * @return the text of stdout, read as strict UTF-8
     * @throws OcxDecodeException when stdout is not valid UTF-8
     */
    public String getStdoutText() {
        try {
            return java.nio.charset.StandardCharsets.UTF_8
                    .newDecoder()
                    .onMalformedInput(java.nio.charset.CodingErrorAction.REPORT)
                    .onUnmappableCharacter(java.nio.charset.CodingErrorAction.REPORT)
                    .decode(java.nio.ByteBuffer.wrap(stdout))
                    .toString();
        } catch (java.nio.charset.CharacterCodingException e) {
            throw new OcxDecodeException(command, new sh.ocx.sdk.json.JsonException("stdout is not valid UTF-8", e));
        }
    }

    /**
     * The bytes the process wrote to stderr.
     *
     * @return a copy of the bytes
     */
    public byte[] getStderr() {
        return stderr.clone();
    }

    /**
     * The command that ran.
     *
     * @return the command words, as the contract spells them
     */
    public String getCommand() {
        return command;
    }

    /**
     * Decodes stdout as the report <code>root</code>, after its <code>schema_version</code> matched.
     *
     * @param <T> the report type
     * @param root the key of the report
     * @return the report
     * @throws OcxContractMismatchException when the document has another <code>schema_version</code>
     * @throws OcxDecodeException when stdout is not that report
     */
    public <T extends sh.ocx.sdk.types.Model> T decode(Root<T> root) {
        try {
            return root.decode(sh.ocx.sdk.json.Json.parseUtf8(stdout), command);
        } catch (sh.ocx.sdk.json.JsonException e) {
            throw new OcxDecodeException(command, e);
        }
    }

    /**
     * Reads the run as a command that can print a report and still fail. A report with exit code zero is a
     * success, a report with another exit code is a failed outcome, and anything else is the error the
     * failure stands for.
     *
     * @param <T> the report type
     * @param root the key of the report
     * @return the outcome, carrying the report in both arms
     * @throws OcxFailedException when stdout is an error document
     * @throws OcxExitedException when the run failed and printed nothing the contract describes
     * @throws OcxContractMismatchException when a document has another <code>schema_version</code>
     * @throws OcxDecodeException when stdout is not that report
     */
    public <T extends sh.ocx.sdk.types.Model> Outcome<T> toOutcome(Root<T> root) {
        if (exitCode.isSuccess()) {
            return new Outcome<>(true, decode(root), exitCode);
        }
        sh.ocx.sdk.types.ErrorDocument document = errorDocument();
        if (document == null && stdout.length != 0) {
            return new Outcome<>(false, decode(root), exitCode);
        }
        throw failure(document);
    }

    /** The error a failed run stands for: the error document when there is one, the bare exit otherwise. */
    private OcxException failure(sh.ocx.sdk.types.@Nullable ErrorDocument document) {
        if (document != null) {
            return OcxFailedException.of(document);
        }
        long value = exitCode.getValue();
        Integer status = value >= Integer.MIN_VALUE && value <= Integer.MAX_VALUE ? Integer.valueOf((int) value) : null;
        return new OcxExitedException(status, stderr, command);
    }

    /** The error document stdout is; null for anything else, which a child may print. */
    private sh.ocx.sdk.types.@Nullable ErrorDocument errorDocument() {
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
            return Roots.ERROR_DOCUMENT.decode(object, command);
        } catch (sh.ocx.sdk.json.JsonException e) {
            throw new OcxDecodeException(command, e);
        }
    }
}
