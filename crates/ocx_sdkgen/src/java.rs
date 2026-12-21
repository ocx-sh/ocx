// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The Java backend: emits the `sh.ocx.sdk` source tree from the IR.
//!
//! The driver concatenates the template files and the emitter output, sorts by path and refuses two files at one
//! path. Every file starts with the three header lines of [`HEADER`]. Emitters and templates compile together only
//! in the emitted tree, so the signatures below are the contract between them: change one here and in its template
//! in the same edit. A Java member is package-private unless its line says `public`; `Nullable` is
//! `org.jspecify.annotations.Nullable`.
//!
//! ```text
//! java.rs     generate(ir: &Ir) -> Result<Vec<GeneratedFile>, String>
//!             assemble(templates: &[(&str, &str)], client_text: &str) -> Result<Vec<GeneratedFile>, String>
//!             splice(template: &str, marker: &str, body: &str) -> Result<String, String>
//!             ocx_template_members() -> &'static BTreeSet<&'static str>   names declared in the `Ocx` template
//! text.rs     with_header(body: &str) -> String
//!             javadoc(indent: &str, text: &str) -> String
//!             string_literal(value: &str) -> String
//!             nullable_type(ty: &str, nullable: bool) -> String
//! names.rs    Names::build(ir: &Ir) -> Result<Names, String>
//!             Names::type_of(&self, name: &str) -> Option<&str>
//!             Names::method_of(&self, path: &[String]) -> Option<&str>
//!             no_required_args(ir: &Ir) -> BTreeSet<Vec<String>>
//!             type_name(name: &str) -> String      getter(wire: &str) -> String
//!             constant(entry: &str) -> String      method(path: &[String]) -> String
//!             setter(id: &str) -> String           field(wire: &str) -> String
//!             args_class(command: &Command) -> String
//!             arm_name(union: &str, tag: &str) -> String
//!             lang_type(simple: &str, arms: &[&str]) -> String
//!             types_type(simple: &str, arms: &[&str]) -> String
//! types.rs    emit(ir: &Ir) -> Result<Vec<GeneratedFile>, String>   one file per contract type, in `types/`
//! args.rs     emit(ir: &Ir) -> Result<Vec<GeneratedFile>, String>   `<Words>Args` and `GlobalOptions`
//! choices.rs  emit(ir: &Ir) -> Result<Vec<GeneratedFile>, String>   one `enum <Id>Choice` per choice type
//! tables.rs   emit(ir: &Ir) -> Result<Vec<GeneratedFile>, String>   `Contract`, `Roots`, `PublicEnv`
//! client.rs   emit(ir: &Ir) -> Result<String, String>               the text spliced at `COMMANDS_MARKER`
//! tpl_*.rs    TEMPLATES: &[(&str, &str)]                            rows of (path, template text)
//!
//! Java members across files, by file:
//! json/Json.java      public static JsonValue parseUtf8(byte[] utf8)      throws JsonException
//! types/Wire.java (final class)
//!   static JsonObject object(JsonValue)
//!   static <T> T required(JsonObject o, String name, Function<JsonValue, T> decode)
//!   static <T> @Nullable T optional(JsonObject o, String name, Function<JsonValue, T> decode)
//!   static <T> Function<JsonValue, List<T>> list(Function<JsonValue, T> element)
//!   static <T> Function<JsonValue, Map<String, T>> map(Function<JsonValue, T> element)
//!   static String string(JsonValue)     static Boolean bool(JsonValue)     static Long integer(JsonValue)
//!   static BigDecimal decimal(JsonValue)     static JsonValue opaque(JsonValue)
//!   static JsonValue requiredOpaque(JsonObject o, String name)   an absent key is refused, `null` is the value
//!   @SafeVarargs static <T extends Model> Map<String, T> index(T... entries)         keyed by the string value
//!   @SafeVarargs static <T extends Model> Map<Long, T> indexByNumber(T... entries)   keyed by the integer value
//!   static Members build()          static Members arm(String tag)       `arm` puts `type` first
//!   Members.put(String name, Object value)             Model, String, Boolean, Long, BigDecimal,
//!   Members.putOptional(String name, @Nullable Object)   JsonValue, List and Map of those; null skipped
//!   Members.done() -> JsonObject
//! types/Unknowns.java (final class)
//!   void field(String name, @Nullable Object value)   walks a Model, a List or a Map below `name`
//!   void here()                                        records the pointer of this value
//!   Unknowns descend(String segment)
//! types/Model.java (public abstract class)
//!   Model()                                  public abstract JsonValue toJson()
//!   abstract void walk(Unknowns)             public final List<String> unknownPointers()
//! types/<Type>.java, emitted by types.rs
//!   public static <Type> fromJson(JsonValue)     public <JsonKind> toJson()     void walk(Unknowns)
//!   ErrorDocument: getCommand() String, getExitCode() ExitCode, getError() ErrorBody
//!   ErrorBody: getKind() ErrorCategory, getDetail() @Nullable ErrorDetail, getRetryable() Boolean
//!   ExitCode: of(long), getValue() long, isSuccess(), getCategory() @Nullable ErrorCategory
//!   VersionData: getVersion() String, getContract() ContractVersions
//!   ContractVersions: getErrors() Long, getCommands() Map<String, Long>, getReports() Map<String, Long>
//!
//! Argv.java (final class)
//!   Argv()     void word(String)     void switchFlag(String longName, boolean enabled)
//!   void flag(String longName, List<String> values, Presence presence, List<String> choices)   no choices: any
//!   void secret(String longName, @Nullable Secret value)
//!   void positional(String id, List<String> values, Presence presence, Hyphen hyphen)
//!   void terminator()     void operand(String id, List<String> values, Presence presence)
//!   Invocation finish()                       throws OcxInvalidArgumentException; the first refusal wins
//!   List<String> tokens()                     what `finish` would assemble, without its refusal check; never throws
//!   static String render(Consumer<Argv> push, String... words)
//!                                             the log rendering: a fresh `Argv`, the words, `push`, then `tokens()`
//!                                             joined by one space, a token that is empty or holds whitespace, `"` or
//!                                             `\` written as the JSON string `new JsonString(token).toString()`
//!   enum Presence { OPTIONAL, REQUIRED }      enum Hyphen { REFUSE, ALLOW }
//!   Invocation: List<String> arguments(), @Nullable Secret stdin()      arguments exclude the binary
//! <Words>Args.java and GlobalOptions.java, emitted by args.rs
//!   void push(Argv argv)     public GlobalOptions()     <Words>Args(<required arguments>)
//!   public String toString()   one statement: `return Argv.render(this::push, "<word>", ...)`, the words of the
//!                              command, none for `GlobalOptions`
//!
//! Exceptions (templates; the family is closed by the constructors)
//!   OcxException(String message, @Nullable String command, @Nullable Throwable cause)
//!   public @Nullable String getCommand()     public boolean isRetryable()
//!   OcxBinaryNotFoundException(String searched)                      public String getSearched()
//!   OcxSpawnException(String reason, @Nullable String command, @Nullable Throwable cause)
//!   OcxFailedException(ErrorDocument document)          public static OcxFailedException of(ErrorDocument)
//!     public ErrorDocument getDocument()     public ExitCode getExitCode()     public ErrorCategory getCategory()
//!     public @Nullable ErrorDetail getDetail()
//!   OcxExitedException(@Nullable Integer status, byte[] stderr, String command)
//!     public @Nullable Integer getStatus()     public byte[] getStderr()
//!   OcxContractMismatchException(String subject, @Nullable String command, int expected, int found)
//!     public String getSubject()     public int getExpected()     public int getFound()      found is 0 when none
//!   OcxUnsupportedException(String found)
//!     public String getFound()     public String getMinimum()        returns `Contract.MINIMUM_OCX` through a method
//!   OcxInvalidArgumentException(String arg, String reason)           public String getArg(), getReason()
//!   OcxDecodeException(String command, JsonException cause)
//!   OcxOutputTooLargeException(String stream, long limit, String command)   public String getStream()
//!     public long getLimit()
//!   OcxCancelledException(@Nullable String command, @Nullable InterruptedException cause)
//!     public static OcxCancelledException of(@Nullable InterruptedException cause)
//!                                    as an interrupted wait builds one; the interrupt flag stays untouched
//!   OcxTimedOutException(Duration timeout, String command)           public Duration getTimeout()
//!
//! Limits.java      public static Limits defaults()
//!   public long getMaxStdout()     public long getMaxStderr()     public Duration getCancelGrace()
//!   public @Nullable Duration getTimeout()
//! CancelToken.java   public CancelToken()     public void cancel()     public boolean isCancelled()
//! Secret.java        public static Secret of(String), ofBytes(byte[])     byte[] toBytes()     a copy
//! Handshake.java     Handshake(String version, ContractVersions contract)
//!   public String getVersion()     public ContractVersions getContract()
//! Outcome.java       Outcome(boolean success, T report, ExitCode exitCode)
//! Stdio.java         public Stdio(java.io.OutputStream stdout, java.io.OutputStream stderr)
//!   public Stdio withStdin(java.io.InputStream stdin)       a copy; the caller's streams are never closed
//!   java.io.OutputStream stdout()     java.io.OutputStream stderr()     @Nullable java.io.InputStream stdin()
//! Streamed.java      Streamed(ExitCode exitCode, String command)
//!   public ExitCode getExitCode()     public String getCommand()
//! Raw.java           Raw(ExitCode exitCode, byte[] stdout, byte[] stderr, String command)
//!   public <T extends Model> T decode(Root<T> root)     public <T extends Model> Outcome<T> toOutcome(Root<T> root)
//! Root.java          Root(String name, Function<JsonValue, T> decoder)     T decode(JsonValue document)
//!   public String getName()     public int getVersion()       the version comes from `Contract`, never a constant
//!
//! Spawn.java (final class)
//!   static Raw run(Launcher launcher, List<String> argv, List<Map.Entry<String, String>> environment,
//!                  @Nullable Secret stdin, Limits limits, @Nullable CancelToken cancel, String command)
//!                  argv[0] is the binary; the stderr handler is the caller's concern
//!   static Streamed stream(Launcher launcher, List<String> argv, List<Map.Entry<String, String>> environment,
//!                          @Nullable Secret stdin, Stdio stdio, Limits limits, @Nullable CancelToken cancel,
//!                          String command)
//!                          the stream call: the pumps of `Pump`, the wait loop, the held-head verdict; throws
//!                          OcxFailedException for a withheld error document; `callStream` has already refused a
//!                          stdin secret together with `stdio.stdin()`
//! Pump.java (final class; one per pipe of a stream call)
//!   static final int IDLE = 0, BUSY = 1, DONE = 2             the values of the write gate of each pump
//!   static Pump output(String thread, Process process, java.io.InputStream pipe, java.io.OutputStream caller,
//!                      boolean holdHead, String command,
//!                      java.util.concurrent.atomic.AtomicReference<@Nullable Throwable> failure)
//!                      starts the daemon thread and returns at once; `holdHead` is true for stdout only
//!   static Pump input(String thread, @Nullable java.io.InputStream caller, @Nullable Secret secret,
//!                     java.io.OutputStream pipe, java.util.concurrent.atomic.AtomicReference<@Nullable Throwable> failure)
//!                     starts the stdin pump, the only code that closes the child's stdin
//!   boolean isEnded()          long exitWaitNanos()      time spent in pipe reads since the exit, `write` excluded
//!   @Nullable ErrorDocument heldDocument()               the document an output pump withheld
//!   int retire()               sets the gate to DONE and returns the previous value; BUSY marks a call still open
//!   Pump.HeadScanner (static final class)     HeadScanner()     void feed(byte next)     boolean isReleased()
//!                                             fed one byte at a time; released is permanent; byte 65,537 releases
//! ChildEnvironment.java (final class)
//!   static List<Map.Entry<String, String>> build(List<Map.Entry<String, String>> parent,
//!       List<Map.Entry<String, @Nullable String>> caller, Path binary, boolean windowsNames)
//!   static List<Map.Entry<String, String>> parent()          the one `System.getenv()` read of the layer
//! Launcher.java      Process start(List<String> argv, List<Map.Entry<String, String>> environment,
//!                                  boolean stdinPipe) throws IOException
//!                    default Process start(argv, environment, stdinPipe, Path directory) throws IOException
//!                                  refuses unless the launcher overrides it
//! ProcessLauncher.java   ProcessLauncher()     implements Launcher; the directory is `ProcessBuilder.directory`
//!
//! Ocx.java, called by the spliced command methods
//!   Ocx(Path binary, Launcher launcher)                        public static Ocx of(Path), discover()
//!   public Ocx withWorkingDir(Path directory)   the working directory of every child; absolute at the call
//!   Argv argv(String... words)                         starts with the globals, then the words
//!   <T extends Model> T call(String command, Root<T> root, Argv argv)
//!   <T extends Model> Outcome<T> callOutcome(String command, Root<T> root, Argv argv)
//!   void callEmpty(String command, Argv argv)
//!   Raw callRaw(String command, List<Root<?>> roots, Argv argv)
//!   Raw callPassthrough(String command, Argv argv)
//!   Streamed callStream(String command, List<Root<?>> roots, Argv argv, Stdio stdio)
//!                              `roots` are the ones `callRaw` verifies; the stream overloads of the seven passthrough
//!                              commands call it
//!   public Handshake handshake()                               cached, shared by every copy
//!
//! Contract.java, emitted by tables.rs
//!   static final String MINIMUM_OCX                            the one package-private constant
//!   public static int errorsVersion()     public static int commandVersion(String command)
//!   public static int reportVersion(String root)
//!   public static SortedSet<String> commands()     public static boolean isKnownCommand(String)
//!   public static SortedSet<String> reports()      every report root but `ErrorDocument`, unmodifiable, sorted
//!   public static boolean isMutating(String)       public static boolean isPassthrough(String)
//!   static Model decodeRoot(String root, JsonValue document)
//! Roots.java, emitted by tables.rs
//!   public static final Root<T> <NAME>          one per report root, `ERROR_DOCUMENT` included
//!   static @Nullable Root<?> byName(String name)
//! ```

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::ir::Ir;
use crate::shape::GeneratedFile;

mod args;
mod choices;
mod client;
mod names;
mod tables;
mod text;
mod tpl_client;
mod tpl_json;
mod tpl_process;
mod tpl_root;
mod types;

/// The directory of the root package inside the output directory.
pub const PACKAGE_ROOT: &str = "sh/ocx/sdk";

/// The two licence lines every template file starts with; the emitter adds the generated-code line after them.
pub const LICENCE: &str = "// SPDX-License-Identifier: Apache-2.0\n// Copyright 2026 The OCX Authors\n";

/// The first three lines of every emitted file; a template file carries the first two itself.
pub const HEADER: &str = "// SPDX-License-Identifier: Apache-2.0\n// Copyright 2026 The OCX Authors\n// Code generated by ocx-sdkgen. DO NOT EDIT.\n";

/// The three packages a template may live in, as directories below the output root.
const PACKAGES: [&str; 3] = ["sh/ocx/sdk", "sh/ocx/sdk/types", "sh/ocx/sdk/json"];

/// The template that holds [`COMMANDS_MARKER`].
const OCX_TEMPLATE: &str = "sh/ocx/sdk/Ocx.java";

/// The line of the `Ocx` template that the command methods replace, once.
pub const COMMANDS_MARKER: &str = "    // sdkgen:commands";

/// Java reserved words and the literals `true`, `false` and `null`, plus `_` and the restricted identifier `yield`,
/// sorted; an identifier that equals one gets a suffix. `yield` is listed because an unqualified call `yield(..)`
/// does not compile; the other restricted identifiers are legal as a method or a field name.
pub const KEYWORDS: &[&str] = &[
    "_",
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "false",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "null",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "true",
    "try",
    "void",
    "volatile",
    "while",
    "yield",
];

/// Type names an emitted type must not take, sorted: every public top-level type of `java.lang` in JDK 25.0.5 and
/// the simple names of the template types, package-private ones included. The prefixes `Json` and `Ocx` are
/// reserved besides these.
pub const RESERVED_TYPES: &[&str] = &[
    "AbstractMethodError",
    "Appendable",
    "Argv",
    "ArithmeticException",
    "ArrayIndexOutOfBoundsException",
    "ArrayStoreException",
    "AssertionError",
    "AutoCloseable",
    "Boolean",
    "BootstrapMethodError",
    "Byte",
    "CancelToken",
    "Capture",
    "CharSequence",
    "Character",
    "ChildEnvironment",
    "Class",
    "ClassCastException",
    "ClassCircularityError",
    "ClassFormatError",
    "ClassLoader",
    "ClassNotFoundException",
    "ClassValue",
    "CloneNotSupportedException",
    "Cloneable",
    "Comparable",
    "Contract",
    "Deprecated",
    "Double",
    "Enum",
    "EnumConstantNotPresentException",
    "EnvName",
    "EnvPattern",
    "EnvVar",
    "Error",
    "Exception",
    "ExceptionInInitializerError",
    "Float",
    "FunctionalInterface",
    "Generated",
    "GlobalOptions",
    "Handshake",
    "IO",
    "IllegalAccessError",
    "IllegalAccessException",
    "IllegalArgumentException",
    "IllegalCallerException",
    "IllegalMonitorStateException",
    "IllegalStateException",
    "IllegalThreadStateException",
    "IncompatibleClassChangeError",
    "IndexOutOfBoundsException",
    "InheritableThreadLocal",
    "InstantiationError",
    "InstantiationException",
    "Integer",
    "InternalError",
    "InterruptedException",
    "Iterable",
    "Launcher",
    "LayerInstantiationException",
    "Limits",
    "LinkageError",
    "Long",
    "MatchException",
    "Math",
    "Model",
    "Module",
    "ModuleLayer",
    "NegativeArraySizeException",
    "NoClassDefFoundError",
    "NoSuchFieldError",
    "NoSuchFieldException",
    "NoSuchMethodError",
    "NoSuchMethodException",
    "NullPointerException",
    "Number",
    "NumberFormatException",
    "Object",
    "OutOfMemoryError",
    "Outcome",
    "Override",
    "Package",
    "Process",
    "ProcessBuilder",
    "ProcessHandle",
    "ProcessLauncher",
    "ProcessTree",
    "PublicEnv",
    "Pump",
    "Raw",
    "Readable",
    "Record",
    "ReflectiveOperationException",
    "Root",
    "Roots",
    "Runnable",
    "Runtime",
    "RuntimeException",
    "RuntimePermission",
    "SafeVarargs",
    "ScopedValue",
    "Secret",
    "SecurityException",
    "SecurityManager",
    "Short",
    "Spawn",
    "StableValue",
    "StackOverflowError",
    "StackTraceElement",
    "StackWalker",
    "StderrHandler",
    "Stdio",
    "Streamed",
    "StrictMath",
    "String",
    "StringBuffer",
    "StringBuilder",
    "StringIndexOutOfBoundsException",
    "SuppressWarnings",
    "System",
    "Thread",
    "ThreadDeath",
    "ThreadGroup",
    "ThreadLocal",
    "Throwable",
    "TypeNotPresentException",
    "UnknownError",
    "Unknowns",
    "UnsatisfiedLinkError",
    "UnsupportedClassVersionError",
    "UnsupportedOperationException",
    "VerifyError",
    "VirtualMachineError",
    "Void",
    "Wire",
    "WrongThreadException",
];

/// Member names of `Ocx` that a command method must not take, sorted: its public members and those of `Object`.
/// [`ocx_template_members`] covers the private ones.
pub const OCX_MEMBERS: &[&str] = &[
    "clone",
    "discover",
    "equals",
    "finalize",
    "getBinary",
    "getClass",
    "handshake",
    "hashCode",
    "notify",
    "notifyAll",
    "of",
    "toString",
    "wait",
    "withCancel",
    "withEnv",
    "withGlobals",
    "withLimits",
    "withSecretEnv",
    "withStderrHandler",
    "withoutEnv",
];

/// The names declared at member level in the `Ocx` template, private and package-private ones included, read from
/// the template text so the set cannot go stale. A command method of the same name would clash with one.
pub fn ocx_template_members() -> &'static BTreeSet<&'static str> {
    static MEMBERS: OnceLock<BTreeSet<&'static str>> = OnceLock::new();
    MEMBERS.get_or_init(|| {
        let template = tpl_client::TEMPLATES
            .iter()
            .find(|(path, _)| *path == OCX_TEMPLATE)
            .map_or("", |(_, text)| *text);
        template
            .lines()
            .filter(|line| {
                line.starts_with("    ")
                    && !line.starts_with("     ")
                    && !line.trim_start().starts_with(['/', '*', '@', '}'])
            })
            .filter_map(|line| line.split('(').next()?.split_whitespace().last())
            .collect()
    })
}

/// Emits every source file, sorted by path. Two runs over the same IR are byte-identical.
///
/// # Errors
///
/// The reason the contract cannot be emitted: a name collision, an exceeded budget or a missing template type.
pub fn generate(ir: &Ir) -> Result<Vec<GeneratedFile>, String> {
    names::Names::build(ir)?;
    let client_text = client::emit(ir)?;
    let templates = [
        tpl_json::TEMPLATES,
        tpl_root::TEMPLATES,
        tpl_process::TEMPLATES,
        tpl_client::TEMPLATES,
    ]
    .concat();
    let mut files = assemble(&templates, &client_text)?;
    files.extend(types::emit(ir)?);
    files.extend(args::emit(ir)?);
    files.extend(choices::emit(ir)?);
    files.extend(tables::emit(ir)?);
    sorted_unique(files)
}

/// Turns the `(path, text)` template rows into files, splicing `client_text` into the `Ocx` row at
/// [`COMMANDS_MARKER`] and leaving every other row as it is but for the header line.
///
/// A set without an `Ocx` row takes only an empty `client_text`, because there is nothing to splice into.
///
/// # Errors
///
/// The reason a row is refused: a repeated path, a path outside the three packages, a name that is not a `.java`
/// file, text without the two licence lines, or a marker that is not in the `Ocx` row exactly once.
pub(crate) fn assemble(templates: &[(&str, &str)], client_text: &str) -> Result<Vec<GeneratedFile>, String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut files = Vec::with_capacity(templates.len());
    for &(path, text) in templates {
        check_template_path(path)?;
        if !seen.insert(path) {
            return Err(format!("the template {path} is listed twice"));
        }
        let body = text
            .strip_prefix(LICENCE)
            .ok_or_else(|| format!("the template {path} does not start with the two licence lines"))?;
        let body = if path == OCX_TEMPLATE {
            splice(body, COMMANDS_MARKER, client_text)?
        } else {
            body.to_owned()
        };
        files.push(GeneratedFile {
            path: PathBuf::from(path),
            contents: text::with_header(&body),
        });
    }
    if !seen.contains(OCX_TEMPLATE) && !client_text.is_empty() {
        return Err("the command methods have no `Ocx` template to be spliced into".to_owned());
    }
    Ok(files)
}

/// `Ok` when `path` is a `.java` file directly inside one of the three packages.
fn check_template_path(path: &str) -> Result<(), String> {
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
    if !PACKAGES.contains(&directory) {
        return Err(format!("the template {path} is outside the three packages"));
    }
    if !name.ends_with(".java") || name == ".java" {
        return Err(format!("the template {path} is not a `.java` file"));
    }
    Ok(())
}

/// `template` with its one `marker` replaced by `body`; a marker that is missing or repeated is an error, because
/// a silent no-op would drop every command method from the output.
pub(crate) fn splice(template: &str, marker: &str, body: &str) -> Result<String, String> {
    match template.matches(marker).count() {
        1 => Ok(template.replacen(marker, body, 1)),
        count => Err(format!("the marker `{}` occurs {count} times, not once", marker.trim())),
    }
}

/// `files` ordered by path, or the first path that two files share.
fn sorted_unique(mut files: Vec<GeneratedFile>) -> Result<Vec<GeneratedFile>, String> {
    files.sort_by(|left, right| left.path.cmp(&right.path));
    if let Some(pair) = files.windows(2).find(|pair| pair[0].path == pair[1].path) {
        return Err(format!("two files are emitted at {}", pair[0].path.display()));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            contents: String::new(),
        }
    }

    #[test]
    fn the_driver_sorts_by_path_and_refuses_a_shared_path() {
        let sorted = sorted_unique(vec![file("b/B.java"), file("a/A.java")]).expect("distinct paths");
        assert_eq!(sorted[0].path, PathBuf::from("a/A.java"));
        let failed = sorted_unique(vec![file("a/A.java"), file("a/A.java")]).expect_err("one path twice");
        assert!(failed.contains("a/A.java"), "{failed}");
    }

    #[test]
    fn the_driver_emits_the_whole_sdk_sorted_by_path() {
        let files = generate(&crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads"))
            .expect("the templates and emitters are consistent");
        assert_eq!(files.len(), 431);
        assert!(
            files.windows(2).all(|pair| pair[0].path < pair[1].path),
            "the files are sorted by path and no path repeats"
        );
    }

    #[test]
    fn a_contract_type_named_stdio_streamed_or_pump_gets_the_type_suffix() {
        for (name, expected) in [
            ("Stdio", "StdioType"),
            ("Streamed", "StreamedType"),
            ("Pump", "PumpType"),
        ] {
            assert_eq!(names::type_name(name), expected, "{name}");
        }
    }

    const LICENSED: &str =
        "// SPDX-License-Identifier: Apache-2.0\n// Copyright 2026 The OCX Authors\n\npackage sh.ocx.sdk;\n";

    fn ocx_template(marker_lines: usize) -> String {
        let marker = format!("{COMMANDS_MARKER}\n").repeat(marker_lines);
        format!("{LICENCE}\npackage sh.ocx.sdk;\n\nfinal class Ocx {{\n{marker}}}\n")
    }

    #[test]
    fn the_header_extends_the_licence_lines() {
        assert!(HEADER.starts_with(LICENCE));
    }

    #[test]
    fn the_template_tables_have_no_duplicate_paths() {
        let all = [
            tpl_json::TEMPLATES,
            tpl_root::TEMPLATES,
            tpl_process::TEMPLATES,
            tpl_client::TEMPLATES,
        ]
        .concat();
        assemble(&all, "").expect("the committed tables are consistent");
        let failed = assemble(&[("sh/ocx/sdk/A.java", LICENSED), ("sh/ocx/sdk/A.java", LICENSED)], "")
            .expect_err("one path twice");
        assert!(failed.contains("sh/ocx/sdk/A.java"), "{failed}");
    }

    #[test]
    fn splice_refuses_a_marker_that_is_missing_or_repeated() {
        assert_eq!(splice("a\nM\nb\n", "M", "X"), Ok("a\nX\nb\n".to_owned()));
        assert!(splice("a\nb\n", "M", "X").is_err());
        assert!(splice("M\nM\n", "M", "X").is_err());
    }

    #[test]
    fn a_template_without_the_licence_lines_is_refused() {
        let no_licence = "package sh.ocx.sdk;\n";
        let one_line = "// SPDX-License-Identifier: Apache-2.0\npackage sh.ocx.sdk;\n";
        for text in [no_licence, one_line] {
            let failed = assemble(&[("sh/ocx/sdk/A.java", text)], "").expect_err("no licence lines");
            assert!(failed.contains("licence"), "{failed}");
        }
    }

    #[test]
    fn a_template_path_outside_the_three_packages_is_refused() {
        for path in [
            "A.java",
            "sh/ocx/A.java",
            "sh/ocx/sdk/other/A.java",
            "sh/ocx/sdk/types/deeper/A.java",
            "module-info.java",
            "sh/ocx/sdk/A.txt",
        ] {
            assert!(assemble(&[(path, LICENSED)], "").is_err(), "{path}");
        }
        let files = assemble(
            &[
                ("sh/ocx/sdk/A.java", LICENSED),
                ("sh/ocx/sdk/types/B.java", LICENSED),
                ("sh/ocx/sdk/json/C.java", LICENSED),
            ],
            "",
        )
        .expect("three packages");
        assert_eq!(files.len(), 3);
    }

    #[test]
    fn the_driver_splices_client_text_into_the_ocx_row_once() {
        let ocx = ocx_template(1);
        let other = LICENSED;
        let files = assemble(
            &[(OCX_TEMPLATE, &ocx), ("sh/ocx/sdk/A.java", other)],
            "    void run() {}\n",
        )
        .expect("one marker");
        let spliced = &files[0].contents;
        assert!(spliced.starts_with(HEADER), "{spliced}");
        assert!(
            spliced.ends_with("final class Ocx {\n    void run() {}\n\n}\n"),
            "{spliced}"
        );
        assert!(!spliced.contains("sdkgen:commands"), "{spliced}");
        assert_eq!(files[1].contents, format!("{HEADER}\npackage sh.ocx.sdk;\n"));

        for markers in [0, 2] {
            let ocx = ocx_template(markers);
            assert!(assemble(&[(OCX_TEMPLATE, &ocx)], "x").is_err(), "{markers} markers");
        }
        assert!(
            assemble(&[("sh/ocx/sdk/A.java", other)], "x").is_err(),
            "no Ocx row, some text"
        );
        assert!(assemble(&[("sh/ocx/sdk/A.java", other)], "").is_ok());
    }

    /// The tree the embedded contract yields, generated once for every whole-output test.
    fn whole() -> &'static [GeneratedFile] {
        static TREE: std::sync::OnceLock<Vec<GeneratedFile>> = std::sync::OnceLock::new();
        TREE.get_or_init(|| {
            generate(&crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads"))
                .expect("the templates and emitters are consistent")
        })
    }

    fn template_rows() -> Vec<(&'static str, &'static str)> {
        [
            tpl_json::TEMPLATES,
            tpl_root::TEMPLATES,
            tpl_process::TEMPLATES,
            tpl_client::TEMPLATES,
        ]
        .concat()
    }

    /// The `/`-joined path of `file`, so a test reads the same on Windows and Unix.
    fn path_of(file: &GeneratedFile) -> String {
        file.path
            .iter()
            .map(|part| part.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// The name a top-level or nested declaration on `line` introduces, for `class`, `interface`, `enum`, `record`
    /// and `@interface`; `None` for any other line.
    fn declared_type(line: &str) -> Option<&str> {
        let mut words = line.split_whitespace();
        words.find(|word| ["class", "interface", "enum", "record", "@interface"].contains(word))?;
        let name = words.next()?;
        let end = name
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(name.len());
        Some(&name[..end]).filter(|name| !name.is_empty())
    }

    /// True when `line` declares a `class`, after any modifiers.
    fn declares_class(line: &str) -> bool {
        let mut rest = line.trim_start();
        while let Some((word, tail)) = rest.split_once(' ') {
            if !matches!(
                word,
                "public" | "protected" | "private" | "static" | "final" | "abstract" | "sealed" | "non-sealed"
            ) {
                break;
            }
            rest = tail;
        }
        rest.starts_with("class ")
    }

    #[test]
    fn java_output_has_three_packages_and_one_type_per_file() {
        let mut package_infos = Vec::new();
        for file in whole() {
            let path = path_of(file);
            let (directory, name) = path.rsplit_once('/').expect("a file sits in a directory");
            assert!(PACKAGES.contains(&directory), "{path} is outside the three packages");
            let stem = name
                .strip_suffix(".java")
                .unwrap_or_else(|| panic!("{path} is not a `.java` file"));
            let package = format!("package {};", directory.replace('/', "."));
            assert!(
                file.contents.lines().any(|line| line == package),
                "{path} has no `{package}` line"
            );
            if stem == "package-info" {
                package_infos.push(directory.to_owned());
                continue;
            }
            let top_level: Vec<_> = file
                .contents
                .lines()
                .filter(|line| !line.starts_with([' ', '\t']))
                .filter_map(declared_type)
                .collect();
            assert_eq!(
                top_level,
                [stem],
                "{path} must hold one top-level type named like the file"
            );
        }
        package_infos.sort();
        let mut packages: Vec<_> = PACKAGES.iter().map(|directory| (*directory).to_owned()).collect();
        packages.sort();
        assert_eq!(package_infos, packages, "one package-info.java per package");
    }

    #[test]
    fn java_two_runs_are_byte_identical() {
        let ir = crate::ir::load(&crate::ir::tests::documents()).expect("the IR loads");
        let first = generate(&ir).expect("first run");
        let second = generate(&ir).expect("second run");
        assert_eq!(first.len(), 431);
        assert_eq!(first.len(), second.len());
        for (left, right) in first.iter().zip(&second) {
            assert_eq!(left.path, right.path);
            assert!(
                left.contents == right.contents,
                "{} differs between runs",
                path_of(left)
            );
        }
    }

    #[test]
    fn every_java_file_carries_the_generated_header() {
        assert_eq!(whole().len(), 431);
        for file in whole() {
            let path = path_of(file);
            let text = &file.contents;
            assert!(text.starts_with(HEADER), "{path}: lines 1 to 3 are not the header");
            assert!(text.is_ascii(), "{path}: not ASCII");
            assert!(!text.contains('\r'), "{path}: holds a carriage return");
            assert!(!text.contains('\t'), "{path}: holds a tab");
            assert!(
                text.ends_with('\n') && !text.ends_with("\n\n"),
                "{path}: not one final newline"
            );
            for (number, line) in text.lines().enumerate() {
                assert!(line == line.trim_end(), "{path}:{}: trailing whitespace", number + 1);
            }
        }
    }

    #[test]
    fn every_java_template_starts_with_the_licence_lines() {
        let rows = template_rows();
        assert!(rows.len() >= 53, "only {} template rows", rows.len());
        for (path, text) in rows {
            assert!(text.starts_with(LICENCE), "{path} lacks the two licence lines");
            assert!(
                !text.starts_with(HEADER),
                "{path} carries the generated line, which only the emitter writes"
            );
        }
    }

    #[test]
    fn java_package_info_marks_every_package_null_marked() {
        let infos: Vec<_> = whole()
            .iter()
            .filter(|file| path_of(file).ends_with("/package-info.java"))
            .collect();
        assert_eq!(infos.len(), 3);
        for directory in PACKAGES {
            let path = format!("{directory}/package-info.java");
            let marked = infos
                .iter()
                .filter(|file| path_of(file) == path)
                .filter(|file| {
                    file.contents
                        .lines()
                        .any(|line| line == "@org.jspecify.annotations.NullMarked")
                })
                .count();
            assert_eq!(
                marked, 1,
                "{path} must be marked `@org.jspecify.annotations.NullMarked` once"
            );
        }
    }

    #[test]
    fn every_emitted_class_carries_generated() {
        let templates: std::collections::BTreeSet<_> = template_rows().iter().map(|(path, _)| *path).collect();
        let mut emitted_classes = 0;
        for file in whole() {
            let path = path_of(file);
            if templates.contains(path.as_str()) {
                continue;
            }
            let mut previous = "";
            for (number, line) in file.contents.lines().enumerate() {
                if declares_class(line) {
                    emitted_classes += 1;
                    assert_eq!(
                        previous.trim(),
                        "@Generated",
                        "{path}:{}: `{}`",
                        number + 1,
                        line.trim()
                    );
                }
                previous = line;
            }
        }
        assert!(
            emitted_classes >= 400,
            "only {emitted_classes} emitted classes were seen"
        );
        for (path, text) in template_rows() {
            let mut previous = "";
            for (number, line) in text.lines().enumerate() {
                assert!(
                    !(declares_class(line) && previous.trim() == "@Generated"),
                    "{path}:{}: a template class carries `@Generated`",
                    number + 1
                );
                previous = line;
            }
        }
    }

    #[test]
    fn no_java_package_declares_a_public_constant_of_a_primitive_or_string() {
        const SCALARS: [&str; 10] = [
            "String",
            "java.lang.String",
            "boolean",
            "byte",
            "short",
            "char",
            "int",
            "long",
            "float",
            "double",
        ];
        let mut found = Vec::new();
        let mut package_private = Vec::new();
        for file in whole() {
            for (number, line) in file.contents.lines().enumerate() {
                let words: Vec<_> = line.split_whitespace().collect();
                let place = format!("{}:{}", path_of(file), number + 1);
                if words.starts_with(&["public", "static", "final"])
                    && words.get(3).is_some_and(|ty| SCALARS.contains(ty))
                {
                    found.push(place);
                } else if words.starts_with(&["static", "final"])
                    && words.get(2).is_some_and(|ty| SCALARS.contains(ty))
                    && path_of(file).ends_with("/Contract.java")
                {
                    package_private.push(place);
                }
            }
        }
        assert!(
            found.is_empty(),
            "a public scalar constant is inlined into callers: {found:?}"
        );
        assert_eq!(
            package_private.len(),
            1,
            "`Contract` holds exactly one package-private scalar constant: {package_private:?}"
        );
        let contract = whole()
            .iter()
            .find(|file| path_of(file) == "sh/ocx/sdk/Contract.java")
            .expect("the contract table is emitted");
        assert!(contract.contents.contains("\n    static final String MINIMUM_OCX = \""));
    }

    /// The `file:line` of each use of a standard stream in `text`.
    fn standard_stream_uses(path: &str, text: &str) -> Vec<String> {
        let mut found = Vec::new();
        for (number, line) in text.lines().enumerate() {
            for stream in ["System.in", "System.out", "System.err"] {
                let mut from = 0;
                while let Some(at) = line[from..].find(stream) {
                    let end = from + at + stream.len();
                    let identifier = line[end..]
                        .chars()
                        .next()
                        .is_some_and(|next| next.is_ascii_alphanumeric() || next == '_');
                    if !identifier {
                        found.push(format!("{path}:{}", number + 1));
                    }
                    from = end;
                }
            }
        }
        found
    }

    #[test]
    fn java_templates_never_touch_the_standard_streams() {
        let mut found = Vec::new();
        for (path, text) in template_rows() {
            found.extend(standard_stream_uses(path, text));
        }
        for file in whole() {
            found.extend(standard_stream_uses(&path_of(file), &file.contents));
        }
        assert!(
            found.is_empty(),
            "the SDK is a library and owns no standard stream: {found:?}"
        );
        assert_eq!(
            standard_stream_uses("x", "a System.err.println(1);\nb System.in.read();\nSystem.inherit();").len(),
            2
        );
    }

    #[test]
    fn the_cancelled_exception_template_holds_the_public_factory_beside_its_constructor() {
        let (_, text) = template_rows()
            .into_iter()
            .find(|(path, _)| *path == "sh/ocx/sdk/OcxCancelledException.java")
            .expect("the template row exists");
        assert!(text.contains("\n    public static OcxCancelledException of(@Nullable InterruptedException cause) {"));
        assert!(
            text.contains(
                "\n    OcxCancelledException(@Nullable String command, @Nullable InterruptedException cause) {"
            )
        );
    }
}
