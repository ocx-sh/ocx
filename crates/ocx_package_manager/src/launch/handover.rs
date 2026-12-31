// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! One OCX hands its command line to another version, and the marker that tells the other one so.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use ocx_launch::depth::next_depth;
use ocx_oci::OcxVersionSpec;
use ocx_store::file_structure::FileStructure;

use crate::tasks::use_version::{ChoiceSource, UseVersionError, UseVersionErrorKind, reported_version};

/// The running build's version, as `ocx version` reports it.
pub(crate) const BUILD_VERSION: &str = match option_env!("__OCX_BUILD_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

/// Why a started OCX runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkerState {
    /// `--use-version` or `OCX_USE_VERSION` chose it.
    Call,
    /// `[self]` of `ocx.lock` chose it.
    Locked,
    /// The text of `use-version` was resolved for this command line.
    Resolved,
    /// It is the installed OCX.
    Installed,
}

impl MarkerState {
    /// The word of this state in the marker text.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Call => "call",
            Self::Locked => "locked",
            Self::Resolved => "resolved",
            Self::Installed => "installed",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        [Self::Call, Self::Locked, Self::Resolved, Self::Installed]
            .into_iter()
            .find(|state| state.as_str() == word)
    }
}

/// The content of [`ocx_env::__OCX_HANDOVER`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// Version of the OCX that wrote the marker.
    pub starter: String,
    pub state: MarkerState,
    /// The chosen version. It has to carry the image index digest, which a tag alone does not.
    pub choice: Option<OcxVersionSpec>,
    /// Path of the started file, in the bytes the OS holds.
    pub program: OsString,
}

impl Marker {
    /// The text form, `1 <starter> <state> <choice or -> <program path>`.
    ///
    /// The path comes last and is not quoted, so it may hold spaces and bytes that are not UTF-8.
    // Read by every later OCX: a change needs a new leading number.
    pub fn to_value(&self) -> OsString {
        let choice = self.choice.as_ref().map_or_else(|| "-".to_owned(), ToString::to_string);
        let mut value = OsString::from(format!("1 {} {} {choice} ", self.starter, self.state.as_str()));
        value.push(&self.program);
        value
    }

    fn from_value(value: &OsStr) -> Option<Self> {
        let mut fields = value.as_encoded_bytes().splitn(5, |byte| *byte == b' ');
        let mut word = || std::str::from_utf8(fields.next()?).ok();
        if word()? != "1" {
            return None;
        }
        // Printed in messages, so it has to be a version: that also keeps control characters out.
        let starter = word()?;
        reported_version(starter)?;
        let state = MarkerState::from_word(word()?)?;
        let choice = match word()? {
            "-" => None,
            text => Some(
                text.parse::<OcxVersionSpec>()
                    .ok()
                    .filter(OcxVersionSpec::is_pinned_digest)?,
            ),
        };
        let program = fields.next().filter(|path| !path.is_empty())?;
        // SAFETY: the bytes come from `as_encoded_bytes` and are cut right after an ASCII space, a boundary the
        // encoding allows.
        let program = unsafe { OsStr::from_encoded_bytes_unchecked(program) };
        Some(Self {
            starter: starter.to_owned(),
            state,
            choice,
            program: program.to_owned(),
        })
    }
}

/// What the marker variable held at startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkerRead {
    Absent,
    /// Another format or garbage; the process runs without a new decision.
    Unreadable,
    Marker(Marker),
}

impl MarkerRead {
    /// Reads the value that [`ocx_env::take_handover_marker`] returned.
    ///
    /// Only an unset variable is [`Self::Absent`]; a set value that cannot be read, the empty one included, is
    /// [`Self::Unreadable`].
    pub fn parse(value: Option<&OsStr>) -> Self {
        match value {
            None => Self::Absent,
            Some(value) => Marker::from_value(value).map_or(Self::Unreadable, Self::Marker),
        }
    }
}

/// Everything a handover gives the started OCX. All else is inherited.
#[derive(Debug, Clone, Copy)]
pub struct HandOver<'a> {
    /// The OCX to start, by its real path; also the path the marker names.
    pub program: &'a Path,
    /// The arguments after the program name, without `--use-version` and its value.
    pub arguments: &'a [OsString],
    /// For [`Marker::starter`]: the OCX the command line was typed to.
    pub starter: &'a str,
    pub state: MarkerState,
    /// [`Marker::choice`], with the image index digest; `None` for [`MarkerState::Installed`].
    pub choice: Option<&'a OcxVersionSpec>,
    /// The new value of `OCX_USE_VERSION`: the text of a call choice or `none`. `None` leaves it as it is.
    pub use_version: Option<&'a OsStr>,
    /// The value of [`ocx_env::__OCX_INSTALLED`], spelled as the launcher pin spells a path.
    pub installed: &'a Path,
    /// Version of `program` for messages; `None` for the installed OCX, whose version is not known.
    pub version: Option<&'a str>,
    /// What chose `program`, for messages; `None` when `self` or `--global` chose the installed OCX.
    pub chosen_by: Option<&'a ChoiceSource>,
}

/// Why a handover did not happen.
pub type HandoverError = UseVersionError;

/// Replaces this process with [`HandOver::program`]; on Windows starts it, waits and exits with its code.
///
/// It raises the launcher depth by one and writes no launch record.
///
/// # Errors
///
/// Returns only on failure: the program cannot be started, or the depth limit is reached.
pub fn hand_over(start: HandOver<'_>) -> HandoverError {
    let failed = |kind| UseVersionError {
        chosen_by: start.chosen_by.cloned(),
        // The installed OCX is no way out of itself.
        stops_command: start.version.is_some(),
        ..UseVersionError::from(kind)
    };
    // Verbatim, so that an empty value is refused and not read as no depth.
    let inherited = ocx_env::__OCX_LAUNCHER_DEPTH.get_raw();
    let Ok(depth) = next_depth(inherited.as_deref()) else {
        return failed(UseVersionErrorKind::Loop {
            previous: start.starter.to_owned(),
            version: start.version.map(str::to_owned),
        });
    };
    let marker = Marker {
        starter: start.starter.to_owned(),
        state: start.state,
        choice: start.choice.cloned(),
        program: start.program.as_os_str().to_owned(),
    };
    let mut changes = vec![
        (ocx_env::__OCX_HANDOVER.name, marker.to_value()),
        (ocx_env::__OCX_INSTALLED.name, start.installed.into()),
        (ocx_env::__OCX_LAUNCHER_DEPTH.name, depth.to_string().into()),
    ];
    changes.extend(
        start
            .use_version
            .map(|value| (ocx_env::OCX_USE_VERSION.name, value.to_owned())),
    );

    let error = replace(start.program, start.arguments, &changed(ocx_env::snapshot(), changes));
    failed(UseVersionErrorKind::StartFailed {
        version: start.version.map(str::to_owned),
        program: start.program.to_owned(),
        reason: error.to_string(),
    })
}

/// `variables` with each name of `changes` set to its value; every other entry stays as it is.
pub(super) fn changed(
    mut variables: Vec<(OsString, OsString)>,
    changes: Vec<(&str, OsString)>,
) -> Vec<(OsString, OsString)> {
    for (name, value) in changes {
        // Windows reads names without case, so an entry spelled differently would shadow the new one.
        variables.retain(|(found, _)| {
            if cfg!(windows) {
                !found.eq_ignore_ascii_case(name)
            } else {
                found != name
            }
        });
        variables.push((name.into(), value));
    }
    variables
}

/// Replaces this process with `program`; returns why it could not.
// Not `Command::exec`: its `execvp` hands a file of an unknown format to `sh`.
#[cfg(unix)]
fn replace(program: &Path, arguments: &[OsString], variables: &[(OsString, OsString)]) -> std::io::Error {
    use std::ffi::{CString, c_char};
    use std::os::unix::ffi::OsStrExt as _;
    use std::time::Duration;

    let c_string = |text: &OsStr| CString::new(text.as_bytes());
    let words = std::iter::once(program.as_os_str()).chain(arguments.iter().map(OsString::as_os_str));
    let argv: Result<Vec<CString>, _> = words.map(c_string).collect();
    let envp: Result<Vec<CString>, _> = variables
        .iter()
        .map(|(name, value)| {
            let mut entry = name.clone();
            entry.push("=");
            entry.push(value);
            c_string(&entry)
        })
        .collect();
    let (argv, envp) = match (argv, envp) {
        (Ok(argv), Ok(envp)) => (argv, envp),
        (Err(error), _) | (_, Err(error)) => return error.into(),
    };
    let pointers = |strings: &[CString]| -> Vec<*const c_char> {
        strings
            .iter()
            .map(|string| string.as_ptr())
            .chain([std::ptr::null()])
            .collect()
    };
    let (argv_pointers, envp_pointers) = (pointers(&argv), pointers(&envp));

    // A Rust program ignores SIGPIPE, and an ignored signal stays ignored in the started one.
    // SAFETY: sets a disposition to one the OS defines; no handler of ours is involved.
    let previous = unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    let mut waited = Duration::ZERO;
    let error = loop {
        // SAFETY: both arrays end with a null pointer and point into `argv` and `envp`, which outlive the call.
        unsafe { libc::execve(argv_pointers[0], argv_pointers.as_ptr(), envp_pointers.as_ptr()) };
        let error = std::io::Error::last_os_error();
        // A file written a moment ago is busy while another process still holds it open for writing.
        if error.kind() != std::io::ErrorKind::ExecutableFileBusy || waited >= Duration::from_secs(1) {
            break error;
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "this process is about to be replaced: nothing else is left to run"
        )]
        std::thread::sleep(Duration::from_millis(10));
        waited += Duration::from_millis(10);
    };
    // SAFETY: puts back what was there, so a message to a closed pipe does not end OCX by the signal.
    unsafe { libc::signal(libc::SIGPIPE, previous) };
    error
}

/// Starts `program`, waits and exits with its code; returns why it could not be started.
#[cfg(windows)]
#[expect(
    clippy::disallowed_methods,
    reason = "stands for replacing the process: the program's status is ocx's status"
)]
fn replace(program: &Path, arguments: &[OsString], variables: &[(OsString, OsString)]) -> std::io::Error {
    match run_child(program, arguments, variables) {
        // All 32 bits, unchanged.
        Ok(code) => std::process::exit(code as i32),
        Err(error) => error,
    }
}

/// A job object that ends its processes when its last handle closes, so also when OCX is ended.
#[cfg(windows)]
pub(super) fn kill_on_close_job() -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{FromRawHandle as _, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::{
        CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    // SAFETY: no security attributes and no name give an anonymous job object.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return None;
    }
    // SAFETY: a valid handle that nothing else owns.
    let job = unsafe { OwnedHandle::from_raw_handle(job) };
    // A process that asks to leave the job may, as it could below a direct start.
    set_job_limits(&job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK).then_some(job)
}

/// Replaces the limits of `job`; `false` when the OS refuses.
#[cfg(windows)]
fn set_job_limits(job: &std::os::windows::io::OwnedHandle, flags: u32) -> bool {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::System::JobObjects::{
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
    };

    // SAFETY: all zeroes is a valid value of this plain struct.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = flags;
    // SAFETY: `limits` is initialised and the size matches its type.
    let set = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    };
    set != 0
}

/// Starts `program` in a job, with the standard handles and no other, and returns its exit code.
///
/// The shape of the launcher's `spawn_child`, which cannot be linked from here.
// A job that cannot be set up is no error, as in the launcher: some hosts refuse the attribute list.
#[cfg(windows)]
fn run_child(program: &Path, arguments: &[OsString], variables: &[(OsString, OsString)]) -> std::io::Result<u32> {
    use std::os::windows::ffi::OsStrExt as _;
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use windows_sys::Win32::Foundation::{ERROR_NOT_SUPPORTED, HANDLE, INVALID_HANDLE_VALUE, TRUE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleCtrlHandler,
    };
    use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
    use windows_sys::Win32::System::Threading::{
        CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
        GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
        UpdateProcThreadAttribute, WaitForSingleObject,
    };
    use windows_sys::core::BOOL;

    unsafe extern "system" fn ignore(_event: u32) -> BOOL {
        TRUE
    }

    let wide = |text: &OsStr| text.encode_wide().collect::<Vec<u16>>();
    // A plain path past MAX_PATH does not start, its `\\?\` form does. The command line keeps the path as given.
    let extended = program
        .to_str()
        .and_then(ocx_launch::windows_path::extended_length_path);
    let application = extended.as_deref().map_or(program.as_os_str(), OsStr::new);
    let application: Vec<u16> = application.encode_wide().chain([0]).collect();
    let command_line = command_line(
        &wide(program.as_os_str()),
        arguments.iter().map(|argument| wide(argument)),
    );
    let mut block = Vec::new();
    for (name, value) in variables {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);

    // Every console event, and before the program exists: it shares the console and handles each one itself.
    // SAFETY: `ignore` has the signature of a handler routine.
    unsafe { SetConsoleCtrlHandler(Some(ignore), TRUE) };

    let job = kill_on_close_job();
    let jobs = job.as_ref().map(|job| [job.as_raw_handle()]);

    // SAFETY: takes a constant and returns a handle this process owns, or none.
    let standard = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|which| unsafe { GetStdHandle(which) });
    let mut handles: Vec<HANDLE> = standard
        .into_iter()
        .filter(|handle| !handle.is_null() && *handle != INVALID_HANDLE_VALUE)
        .collect();
    let all_standard = handles.len() == standard.len();
    // The handle list takes no duplicates, and standard output and error are often one handle.
    handles.sort_unstable();
    handles.dedup();

    // SAFETY: all zeroes is the documented initial state.
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    if all_standard {
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = standard[0];
        startup.StartupInfo.hStdOutput = standard[1];
        startup.StartupInfo.hStdError = standard[2];
    }

    let count = u32::from(!handles.is_empty()) + u32::from(jobs.is_some());
    let mut size = 0;
    // SAFETY: a null list asks for the size only.
    unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &mut size) };
    let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
    let list = buffer.as_mut_ptr().cast();
    // SAFETY: `list` has the size the call above asked for.
    let listed = count > 0 && unsafe { InitializeProcThreadAttributeList(list, count, 0, &mut size) } != 0;
    let add = |attribute: u32, value: *const HANDLE, length: usize| {
        // SAFETY: `list` is initialised, and `value` points to `length` entries that outlive the start.
        unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                attribute as usize,
                value.cast(),
                length * size_of::<HANDLE>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            ) != 0
        }
    };
    let scoped = listed
        && (handles.is_empty() || add(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles.as_ptr(), handles.len()))
        && jobs
            .as_ref()
            .is_none_or(|jobs| add(PROC_THREAD_ATTRIBUTE_JOB_LIST, jobs.as_ptr(), jobs.len()));

    // SAFETY: all zeroes is valid; `CreateProcessW` fills it in.
    let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let mut create = |startup: *const STARTUPINFOW, flags: u32| {
        // The call may write into the command line, so each try has its own copy.
        let mut command_line = command_line.clone();
        // SAFETY: every string and the environment block end with NUL, and `startup` and its list outlive the call.
        unsafe {
            CreateProcessW(
                application.as_ptr(),
                command_line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                i32::from(!handles.is_empty()),
                CREATE_UNICODE_ENVIRONMENT | flags,
                block.as_ptr().cast(),
                std::ptr::null(),
                startup,
                &mut process,
            ) != 0
        }
    };
    let mut created = false;
    if scoped {
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = list;
        created = create((&raw const startup).cast(), EXTENDED_STARTUPINFO_PRESENT);
    }
    let refused = !created && scoped;
    let unsupported = refused && std::io::Error::last_os_error().raw_os_error() == Some(ERROR_NOT_SUPPORTED as i32);
    let in_job = created;
    if !scoped || unsupported {
        log::debug!("starting without the handle and job lists");
        startup.StartupInfo.cb = size_of::<STARTUPINFOW>() as u32;
        created = create((&raw const startup).cast(), 0);
    }
    // Read before anything else can overwrite it.
    let error = (!created).then(std::io::Error::last_os_error);
    if listed {
        // SAFETY: initialised above and deleted once.
        unsafe { DeleteProcThreadAttributeList(list) };
    }
    if let Some(error) = error {
        return Err(error);
    }

    // SAFETY: two handles of a successful start, each owned once.
    let (child, _thread) = unsafe {
        (
            OwnedHandle::from_raw_handle(process.hProcess),
            OwnedHandle::from_raw_handle(process.hThread),
        )
    };
    if let Some(job) = &job
        && !in_job
    {
        // SAFETY: two valid handles.
        unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) };
    }
    // SAFETY: a valid process handle.
    if unsafe { WaitForSingleObject(child.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0 {
        return Err(std::io::Error::last_os_error());
    }
    // The program ended by itself, so what it left running stays, as below a direct start. Only an end of OCX
    // while it waits still ends everything in the job.
    if let Some(job) = &job {
        set_job_limits(job, 0);
    }
    let mut code = 0;
    // SAFETY: a valid process handle and a place for one number.
    if unsafe { GetExitCodeProcess(child.as_raw_handle(), &mut code) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(code)
}

/// The Windows command line of `program` and `arguments`, quoted as the C runtime reads it, with a NUL at the end.
#[cfg(any(windows, test))]
fn command_line(program: &[u16], arguments: impl IntoIterator<Item = Vec<u16>>) -> Vec<u16> {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;

    // The first word is read by a rule without escapes, and a path holds no quote.
    let mut line = vec![QUOTE];
    line.extend_from_slice(program);
    line.push(QUOTE);
    for argument in arguments {
        line.push(u16::from(b' '));
        if !argument.is_empty() && argument.iter().all(|&unit| unit > u16::from(b' ') && unit != QUOTE) {
            line.extend(argument);
            continue;
        }
        line.push(QUOTE);
        // Backslashes count only ahead of a quote, where each is doubled.
        let mut backslashes = 0;
        for unit in argument {
            if unit == BACKSLASH {
                backslashes += 1;
            } else {
                if unit == QUOTE {
                    line.extend(std::iter::repeat_n(BACKSLASH, backslashes + 1));
                }
                backslashes = 0;
            }
            line.push(unit);
        }
        line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
        line.push(QUOTE);
    }
    line.push(0);
    line
}

/// The installed OCX, seen from a process whose own file is `running`.
///
/// A file behind `current` of `$OCX_HOME` or outside the package store is itself the installed OCX. A file of the
/// store takes [`ocx_env::__OCX_INSTALLED`] when that is an absolute path to a file, `current` when the file it
/// names is gone, and `running` otherwise.
pub async fn installed_ocx(file_structure: &FileStructure, running: &Path) -> PathBuf {
    let current = file_structure
        .ocx_install_bin_path()
        .join(if cfg!(windows) { "ocx.exe" } else { "ocx" });
    let named = ocx_env::__OCX_INSTALLED.get_os().map(PathBuf::from);
    let named_is_file = match &named {
        Some(path) => tokio::fs::metadata(path).await.is_ok_and(|found| found.is_file()),
        None => false,
    };
    // Every side resolved, so a link in `$OCX_HOME` or in `running` does not hide where the file lies.
    let real = tokio::fs::canonicalize(running)
        .await
        .unwrap_or_else(|_| running.to_owned());
    let current_real = tokio::fs::canonicalize(&current).await.ok();
    let store = tokio::fs::canonicalize(file_structure.packages.root()).await.ok();
    pick_installed(Installed {
        running,
        running_is_current: current_real.as_ref() == Some(&real),
        running_in_store: store.is_some_and(|store| real.starts_with(store)),
        named: named.as_deref().map(|path| (path, named_is_file)),
        current: current_real.is_some().then_some(current.as_path()),
    })
    .to_owned()
}

/// What [`pick_installed`] decides on.
#[derive(Debug, Clone, Copy)]
struct Installed<'a> {
    running: &'a Path,
    running_is_current: bool,
    running_in_store: bool,
    /// [`ocx_env::__OCX_INSTALLED`] when set, and whether a file is there.
    named: Option<(&'a Path, bool)>,
    /// `current` of `$OCX_HOME`, when it exists.
    current: Option<&'a Path>,
}

fn pick_installed(facts: Installed<'_>) -> &Path {
    if facts.running_is_current || !facts.running_in_store {
        return facts.running;
    }
    match facts.named {
        // A relative value would name a file of whatever directory the command runs in.
        Some((named, is_file)) if named.is_absolute() => {
            if is_file {
                named
            } else {
                facts.current.unwrap_or(facts.running)
            }
        }
        _ => facts.running,
    }
}

/// The environment of an OCX started for OCX's own work: the marker for exactly `program`, so it never
/// chooses a version again, and on Windows `SystemRoot`.
///
/// The caller clears everything else. A testing build also passes the start log on.
pub fn exact_start(
    program: &Path,
    state: MarkerState,
    choice: Option<&OcxVersionSpec>,
) -> Vec<(&'static str, OsString)> {
    let marker = Marker {
        starter: BUILD_VERSION.to_owned(),
        state,
        choice: choice.cloned(),
        program: program.as_os_str().to_owned(),
    };
    let mut environment = vec![(ocx_env::__OCX_HANDOVER.name, marker.to_value())];
    // Windows cannot load a program's system libraries without it.
    if cfg!(windows)
        && let Some(root) = ocx_env::SYSTEM_ROOT.get_os()
    {
        environment.push((ocx_env::SYSTEM_ROOT.name, root));
    }
    // Or the start of a version query would go uncounted.
    #[cfg(any(test, feature = "__testing"))]
    if let Some(log) = ocx_env::__OCX_TESTING_START_LOG.get_os() {
        environment.push((ocx_env::__OCX_TESTING_START_LOG.name, log));
    }
    environment
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest() -> ocx_oci::Digest {
        ocx_oci::Digest::try_from(format!("sha256:{}", "a".repeat(64)).as_str()).expect("a well-formed digest")
    }

    fn marker(state: MarkerState, choice: Option<OcxVersionSpec>, program: impl Into<OsString>) -> Marker {
        Marker {
            starter: "0.9.1".to_owned(),
            state,
            choice,
            program: program.into(),
        }
    }

    #[test]
    fn marker_text_form() {
        let hex = "a".repeat(64);
        let pinned = OcxVersionSpec::TagAndDigest {
            tag: "0.8.3".to_owned(),
            digest: digest(),
        };
        let cases = [
            (
                marker(MarkerState::Call, Some(pinned), "/store/bin/ocx"),
                format!("1 0.9.1 call 0.8.3@sha256:{hex} /store/bin/ocx"),
            ),
            (
                marker(
                    MarkerState::Locked,
                    Some(OcxVersionSpec::Digest(digest())),
                    "/a dir/with spaces/ocx",
                ),
                format!("1 0.9.1 locked sha256:{hex} /a dir/with spaces/ocx"),
            ),
            (
                marker(MarkerState::Resolved, None, "/ocx"),
                "1 0.9.1 resolved - /ocx".to_owned(),
            ),
            (
                marker(MarkerState::Installed, None, "/ocx"),
                "1 0.9.1 installed - /ocx".to_owned(),
            ),
        ];
        for (marker, expected) in cases {
            assert_eq!(marker.to_value(), OsString::from(&expected));
            assert_eq!(
                MarkerRead::parse(Some(OsStr::new(&expected))),
                MarkerRead::Marker(marker),
                "{expected:?}"
            );
        }
    }

    #[test]
    fn marker_of_every_published_version_form_is_read() {
        for starter in [
            "0.7.0",
            "0.7.0-rc1",
            "0.7.0-canary+20261230120000",
            "0.7.0-pr12+20261230120000",
            "0.7.0-dev+20261230120000",
            BUILD_VERSION,
        ] {
            let value = format!("1 {starter} installed - /ocx");
            assert!(
                matches!(MarkerRead::parse(Some(OsStr::new(&value))), MarkerRead::Marker(marker) if marker.starter == starter),
                "{value:?}"
            );
        }
    }

    /// The starter is read as the lower limit reads a reported version.
    #[test]
    fn marker_reads_a_starter_as_the_lower_limit_does() {
        for (starter, read) in [
            ("1.0.0-rc.1", true),
            ("1.0.0+20270101", true),
            ("1.0.0-rc.1+20270101", true),
            ("1.0", false),
            ("latest", false),
        ] {
            let value = format!("1 {starter} installed - /ocx");
            let marker = MarkerRead::parse(Some(OsStr::new(&value)));
            assert_eq!(matches!(marker, MarkerRead::Marker(_)), read, "{value:?}");
        }
    }

    #[test]
    fn marker_that_cannot_be_read_is_never_absent() {
        assert_eq!(MarkerRead::parse(None), MarkerRead::Absent);

        let hex = "a".repeat(64);
        let cases = [
            String::new(),
            " ".to_owned(),
            "garbage".to_owned(),
            "2 0.9.1 installed - /ocx".to_owned(),
            "01 0.9.1 installed - /ocx".to_owned(),
            " 1 0.9.1 installed - /ocx".to_owned(),
            "1  0.9.1 installed - /ocx".to_owned(),
            "1 0.9.1 installed -".to_owned(),
            "1 0.9.1 installed - ".to_owned(),
            "1 0.9.1 installed /ocx".to_owned(),
            "1 latest installed - /ocx".to_owned(),
            "1 - installed - /ocx".to_owned(),
            "1 0.9.1\n installed - /ocx".to_owned(),
            "1 \t0.9.1 installed - /ocx".to_owned(),
            "1 0.9.1\u{1b}[31m installed - /ocx".to_owned(),
            "1 0.9.1-rc\u{7f} installed - /ocx".to_owned(),
            "1 0.9.1\u{85} installed - /ocx".to_owned(),
            "1 0.9.1 Installed - /ocx".to_owned(),
            "1 0.9.1 later - /ocx".to_owned(),
            "1 0.9.1 call 0.8.3 /ocx".to_owned(),
            "1 0.9.1 call  /ocx".to_owned(),
            "1 0.9.1 call sha256:abc /ocx".to_owned(),
            format!("1 0.9.1 call @sha256:{hex} /ocx"),
            format!("1 0.9.1 call sha256:{hex}\n /ocx"),
        ];
        for value in cases {
            assert_eq!(
                MarkerRead::parse(Some(OsStr::new(&value))),
                MarkerRead::Unreadable,
                "{value:?}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn marker_with_a_field_that_is_not_utf8_is_unreadable() {
        use std::os::unix::ffi::OsStrExt;

        for value in [
            b"\xff 0.9.1 installed - /ocx".as_slice(),
            b"1 0.9.\xff installed - /ocx",
            b"1 0.9.1 install\xff - /ocx",
            b"1 0.9.1 call \xff /ocx",
        ] {
            assert_eq!(
                MarkerRead::parse(Some(OsStr::from_bytes(value))),
                MarkerRead::Unreadable
            );
        }
    }

    fn absolute(name: &str) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(format!(r"C:\{name}"))
        } else {
            PathBuf::from(format!("/{name}"))
        }
    }

    #[test]
    fn the_installed_ocx_by_what_the_file_system_answers() {
        let (running, current, named) = (absolute("running"), absolute("current"), absolute("named"));
        let relative = PathBuf::from("named");
        let base = Installed {
            running: &running,
            running_is_current: false,
            running_in_store: true,
            named: None,
            current: Some(&current),
        };
        let valid = Some((named.as_path(), true));
        let gone = Some((named.as_path(), false));
        let cases = [
            ("no variable", base, &running),
            (
                "running is current",
                Installed {
                    running_is_current: true,
                    named: valid,
                    ..base
                },
                &running,
            ),
            (
                "outside the store",
                Installed {
                    running_in_store: false,
                    named: valid,
                    ..base
                },
                &running,
            ),
            (
                "outside the store, variable gone",
                Installed {
                    running_in_store: false,
                    named: gone,
                    ..base
                },
                &running,
            ),
            // Whoever set it: absolute, a file and a running file of the store are all that is asked.
            ("a valid variable", Installed { named: valid, ..base }, &named),
            (
                "a valid variable without current",
                Installed {
                    named: valid,
                    current: None,
                    ..base
                },
                &named,
            ),
            ("the file is gone", Installed { named: gone, ..base }, &current),
            (
                "the file is gone and there is no current",
                Installed {
                    named: gone,
                    current: None,
                    ..base
                },
                &running,
            ),
            (
                "a relative path to a file",
                Installed {
                    named: Some((&relative, true)),
                    ..base
                },
                &running,
            ),
            (
                "a relative path to nothing",
                Installed {
                    named: Some((&relative, false)),
                    ..base
                },
                &running,
            ),
        ];
        for (case, facts, expected) in cases {
            assert_eq!(pick_installed(facts), expected.as_path(), "{case}");
        }
    }

    /// The questions the file system is asked, on a real store with a real `current` link.
    #[test]
    fn the_installed_ocx_of_a_real_home() {
        let temp = tempfile::tempdir().expect("tempdir");
        let root = dunce::canonicalize(temp.path()).expect("canonical tempdir");
        let file_structure = FileStructure::with_root(root.join("home"));
        let name = if cfg!(windows) { "ocx.exe" } else { "ocx" };
        let file = |directory: PathBuf| {
            std::fs::create_dir_all(&directory).expect("directory");
            std::fs::write(directory.join(name), b"").expect("file");
            directory.join(name)
        };
        let installed_package = file_structure.packages.root().join("installed");
        let in_current = file(installed_package.join("content").join("bin"));
        let chosen = file(
            file_structure
                .packages
                .root()
                .join("chosen")
                .join("content")
                .join("bin"),
        );
        let outside = file(root.join("build"));
        let current = file_structure.ocx_install_bin_path().join(name);
        let link = current.ancestors().nth(3).expect("the `current` link");
        std::fs::create_dir_all(link.parent().expect("its directory")).expect("directory");
        ocx_util::fs::symlink::create(&installed_package, link).expect("link");

        let runtime = tokio::runtime::Builder::new_current_thread().build().expect("runtime");
        let env = ocx_env::overrides::lock();
        let ask = |running: &Path| runtime.block_on(installed_ocx(&file_structure, running));

        env.set(&ocx_env::__OCX_INSTALLED, outside.to_str().expect("UTF-8"));
        assert_eq!(ask(&chosen), outside, "a chosen version takes the variable");
        assert_eq!(ask(&in_current), in_current, "the file behind `current` is itself");
        // macOS and Windows give the running file as it was started.
        assert_eq!(ask(&current), current, "a start through `current` is the same file");
        assert_eq!(ask(&outside), outside);

        env.set(&ocx_env::__OCX_INSTALLED, root.join("gone").to_str().expect("UTF-8"));
        assert_eq!(ask(&chosen), current, "a file that is gone falls back to `current`");

        // A directory is no file to start.
        env.set(&ocx_env::__OCX_INSTALLED, root.to_str().expect("UTF-8"));
        assert_eq!(ask(&chosen), current);

        env.remove(&ocx_env::__OCX_INSTALLED);
        assert_eq!(ask(&chosen), chosen);
    }

    #[cfg(unix)]
    #[test]
    fn marker_text_keeps_path_bytes_that_are_not_utf8() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};

        let program = OsString::from_vec(b"/store/\xff/ocx".to_vec());
        let value = marker(MarkerState::Installed, None, program).to_value();
        assert_eq!(value.as_bytes(), b"1 0.9.1 installed - /store/\xff/ocx");
    }

    #[test]
    fn exact_start_carries_the_marker_and_nothing_of_the_caller() {
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::SYSTEM_ROOT, r"C:\Windows");
        env.set(&ocx_env::OCX_OFFLINE, "1");

        let started = exact_start(Path::new("/store/bin/ocx"), MarkerState::Locked, None);

        let value = OsString::from(format!("1 {BUILD_VERSION} locked - /store/bin/ocx"));
        let mut expected = vec![(ocx_env::__OCX_HANDOVER.name, value)];
        if cfg!(windows) {
            expected.push((ocx_env::SYSTEM_ROOT.name, OsString::from(r"C:\Windows")));
        }
        assert_eq!(started, expected);
    }

    #[test]
    fn exact_start_passes_the_start_log_on_in_a_testing_build() {
        let env = ocx_env::overrides::lock();
        env.set(&ocx_env::__OCX_TESTING_START_LOG, "/log/starts");

        let started = exact_start(Path::new("/store/bin/ocx"), MarkerState::Installed, None);

        let log = (ocx_env::__OCX_TESTING_START_LOG.name, OsString::from("/log/starts"));
        assert!(started.contains(&log), "{started:?}");
    }

    #[test]
    fn a_windows_command_line_reads_back_as_the_same_arguments() {
        let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let cases = [
            ("plain", "plain"),
            ("", r#""""#),
            ("a b", r#""a b""#),
            ("a\tb", "\"a\tb\""),
            ("x\r\ny", "\"x\r\ny\""),
            (r#"a"b"#, r#""a\"b""#),
            (r"a\b\", r"a\b\"),
            (r"a b\", r#""a b\\""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            (r#"\\""#, r#""\\\\\"""#),
        ];
        for (argument, quoted) in cases {
            let line = command_line(&wide(r"C:\a dir\ocx.exe"), [wide(argument)]);
            let expected = format!("\"C:\\a dir\\ocx.exe\" {quoted}\0");
            assert_eq!(String::from_utf16_lossy(&line), expected, "{argument:?}");
        }
        // Two arguments stay two, in order, and a lone surrogate passes as it is.
        let line = command_line(&wide("o"), [vec![0xd800], wide("b")]);
        assert_eq!(line, [0x22, 0x6f, 0x22, 0x20, 0xd800, 0x20, 0x62, 0]);
    }

    // The tests below run `hand_over` in a process of its own, because success replaces it.

    /// The helper reads what to hand over from these files of its working directory.
    const PROGRAM_FILE: &str = "handover-program";
    const ARGUMENTS_FILE: &str = "handover-arguments";
    const USE_VERSION_FILE: &str = "handover-use-version";
    /// What the helper writes: its process id, then the failure when `hand_over` returned.
    const HELPER_PID_FILE: &str = "helper-pid";
    const ERROR_FILE: &str = "handover-error";
    /// Its presence makes the program the installed OCX, whose version is not known.
    const INSTALLED_FILE: &str = "installed";
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

    /// Not a test of its own: without the files of a scenario it does nothing.
    #[test]
    fn handover_helper() {
        let Ok(program) = std::fs::read_to_string(PROGRAM_FILE) else {
            return;
        };
        let arguments = read_list(Path::new(ARGUMENTS_FILE));
        let use_version = std::fs::read_to_string(USE_VERSION_FILE).ok().map(OsString::from);
        let choice = OcxVersionSpec::Digest(digest());
        let chosen_by = ChoiceSource::Variable;
        std::fs::write(HELPER_PID_FILE, std::process::id().to_string()).expect("write the pid");

        let error = hand_over(HandOver {
            program: Path::new(&program),
            arguments: &arguments,
            starter: "0.9.1",
            state: MarkerState::Call,
            choice: Some(&choice),
            use_version: use_version.as_deref(),
            installed: Path::new("/installed/ocx"),
            version: (!Path::new(INSTALLED_FILE).exists()).then_some("0.8.3"),
            chosen_by: Some(&chosen_by),
        });

        let code = ocx_exit::ClassifyExitCode::classify(&error).map_or(1, |code| code as u8);
        std::fs::write(ERROR_FILE, format!("{code}\n{error}")).expect("write the error");
    }

    /// Writes a NUL after each entry, so an empty one stays visible.
    fn write_list(file: &Path, entries: &[OsString]) {
        let mut bytes = Vec::new();
        for entry in entries {
            bytes.extend_from_slice(entry.as_encoded_bytes());
            bytes.push(0);
        }
        std::fs::write(file, bytes).expect("write the list");
    }

    fn read_list(file: &Path) -> Vec<OsString> {
        let bytes = std::fs::read(file).expect("read the list");
        let mut entries: Vec<&[u8]> = bytes.split(|byte| *byte == 0).collect();
        entries.pop();
        entries
            .into_iter()
            // SAFETY: the bytes come from `as_encoded_bytes`, or on Unix are any bytes, and are cut at a NUL.
            .map(|entry| unsafe { OsStr::from_encoded_bytes_unchecked(entry) }.to_owned())
            .collect()
    }

    /// The helper, ready to hand over to `program` in `directory`, with `variables` as its whole environment.
    #[expect(
        clippy::disallowed_types,
        reason = "test-only re-run of the test binary, which `hand_over` replaces"
    )]
    fn helper(directory: &Path, program: &Path, variables: &[(&str, &str)]) -> std::process::Command {
        std::fs::write(directory.join(PROGRAM_FILE), program.to_str().expect("UTF-8")).expect("write the program");
        if !directory.join(ARGUMENTS_FILE).exists() {
            write_list(&directory.join(ARGUMENTS_FILE), &[]);
        }
        // A name that matches no test runs nothing, and every caller then fails.
        let name = "launch::handover::tests::handover_helper";
        let mut command = std::process::Command::new(std::env::current_exe().expect("the test binary"));
        command
            .args(["--exact", name, "--nocapture", "--test-threads=1"])
            .current_dir(directory)
            .env_clear()
            .envs(variables.iter().copied())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(directory.join("stderr")).expect("stderr file"));
        command
    }

    /// The exit code of `child`; reaching the limit is a failure.
    #[expect(clippy::disallowed_methods, reason = "a poll loop around a blocking child")]
    fn finish(mut child: std::process::Child) -> Option<i32> {
        let end = std::time::Instant::now() + LIMIT;
        loop {
            if let Some(status) = child.try_wait().expect("wait") {
                return status.code();
            }
            if std::time::Instant::now() > end {
                child.kill().expect("kill");
                panic!("the handover did not end within {LIMIT:?}");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// The exit code and the message of a `hand_over` that returned.
    fn failure(directory: &Path) -> (String, String) {
        let text = std::fs::read_to_string(directory.join(ERROR_FILE)).expect("hand_over returned an error");
        let (code, message) = text.split_once('\n').expect("code and message");
        (code.to_owned(), message.to_owned())
    }

    #[cfg(unix)]
    fn script(path: &Path, content: &[u8], mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;

        std::fs::write(path, content).expect("write the program");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("set the mode");
    }

    /// Records its process id, arguments and environment, and ends with 7.
    #[cfg(unix)]
    const RECORDER: &[u8] = b"#!/bin/sh
echo $$ > pid
for argument in \"$@\"; do printf '%s\\0' \"$argument\"; done > arguments
if [ -r /proc/$$/environ ]; then cat /proc/$$/environ; else env -0; fi > environment
if [ -r /proc/$$/status ]; then grep '^SigIgn:' /proc/$$/status > ignored; fi
exit 7
";

    #[cfg(unix)]
    #[test]
    fn a_handover_replaces_the_process_and_changes_only_what_it_names() {
        use std::collections::BTreeMap;
        use std::os::unix::ffi::OsStringExt as _;

        let raw = |bytes: &[u8]| OsString::from_vec(bytes.to_vec());
        let arguments = vec![
            raw(b""),
            raw(b"--use-version"),
            raw(b"a b"),
            raw(b"\"quoted\" 'single'"),
            raw(b"line\nbreak\r"),
            raw(b"\xff\xfe not UTF-8"),
            raw(b"--"),
            raw(b"-X"),
            raw(&b"long".repeat(25_000)),
            raw(b""),
        ];
        let inherited = [
            ("PATH", "/usr/bin:/bin"),
            ("OCX_USE_VERSION", "old"),
            ("OCX_BINARY_PIN", "/pin/ocx"),
            ("__OCX_INSTALLED", "/stale/ocx"),
            ("__OCX_HANDOVER", "stale"),
            ("__OCX_LAUNCHER_DEPTH", "4"),
            ("Mixed_Case", "kept"),
        ];
        for use_version in [Some("0.8.3"), None] {
            let temp = tempfile::tempdir().expect("tempdir");
            let directory = temp.path();
            let program = directory.join("a program");
            script(&program, RECORDER, 0o755);
            write_list(&directory.join(ARGUMENTS_FILE), &arguments);
            if let Some(value) = use_version {
                std::fs::write(directory.join(USE_VERSION_FILE), value).expect("write the value");
            }
            let mut command = helper(directory, &program, &inherited);
            command.env("NOT_UTF8", raw(b"\xff"));

            let code = finish(command.spawn().expect("start the helper"));

            let read = |file: &str| std::fs::read_to_string(directory.join(file)).unwrap_or_default();
            assert_eq!(code, Some(7), "{}", read(ERROR_FILE));
            assert_eq!(read("stderr"), "", "a handover prints nothing");
            assert_eq!(read("pid").trim(), read(HELPER_PID_FILE), "the same process");
            assert_eq!(read_list(&directory.join("arguments")), arguments);
            #[cfg(target_os = "linux")]
            {
                let mask = read("ignored");
                let mask = u64::from_str_radix(mask.trim_start_matches("SigIgn:").trim(), 16).expect("a signal mask");
                assert_eq!(mask & (1 << (libc::SIGPIPE - 1)), 0, "SIGPIPE is not left ignored");
            }

            let mut expected: BTreeMap<OsString, OsString> = inherited
                .iter()
                .map(|(name, value)| ((*name).into(), (*value).into()))
                .collect();
            let marker = format!("1 0.9.1 call sha256:{} {}", "a".repeat(64), program.display());
            for (name, value) in [
                ("NOT_UTF8", raw(b"\xff")),
                ("__OCX_HANDOVER", marker.into()),
                ("__OCX_INSTALLED", "/installed/ocx".into()),
                ("__OCX_LAUNCHER_DEPTH", "5".into()),
                ("OCX_USE_VERSION", use_version.unwrap_or("old").into()),
            ] {
                expected.insert(name.into(), value);
            }
            // A list, so that a name given twice shows.
            let mut seen: Vec<(OsString, OsString)> = read_list(&directory.join("environment"))
                .into_iter()
                .map(|entry| {
                    let mut bytes = entry.into_vec();
                    let at = bytes.iter().position(|byte| *byte == b'=').expect("a variable");
                    let value = bytes.split_off(at + 1);
                    bytes.pop();
                    (OsString::from_vec(bytes), OsString::from_vec(value))
                })
                // What `sh` itself adds, where its start environment cannot be read back.
                .filter(|(name, _)| !["PWD", "SHLVL", "_", "OLDPWD"].iter().any(|own| name == own))
                // CoreFoundation sets it in the process that records, so it never arrived.
                .filter(|(name, _)| !(cfg!(target_os = "macos") && name == "__CF_USER_TEXT_ENCODING"))
                .collect();
            seen.sort();
            assert_eq!(seen, expected.into_iter().collect::<Vec<_>>());
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_handover_ends_with_the_exit_code_of_the_program() {
        let temp = tempfile::tempdir().expect("tempdir");
        let system = ocx_env::SYSTEM_ROOT.get().expect("SystemRoot");
        let program = PathBuf::from(&system).join("System32").join("cmd.exe");
        // The code of a process ended by Ctrl-C: all 32 bits are used.
        let code = -1_073_741_510;
        let arguments = ["/d", "/c", "exit", "/b"].map(OsString::from).into_iter();
        let arguments: Vec<OsString> = arguments.chain([code.to_string().into()]).collect();
        write_list(&temp.path().join(ARGUMENTS_FILE), &arguments);

        let ended = finish(
            helper(temp.path(), &program, &[("SystemRoot", &system)])
                .spawn()
                .expect("start the helper"),
        );

        assert_eq!(ended, Some(code));
    }

    /// The second process of the tests of what stays running: the helper's program writes its id.
    #[cfg(windows)]
    const STRAGGLER_FILE: &str = "handover-straggler";
    #[cfg(windows)]
    const STRAGGLER_PID_FILE: &str = "straggler-pid";

    /// Not a test of its own: the program a handover starts, which starts a long-running second process.
    #[cfg(windows)]
    #[test]
    #[expect(clippy::disallowed_types, reason = "test-only process that stays or is ended")]
    #[expect(clippy::zombie_processes, reason = "leaving it unwaited is what the test is about")]
    fn handover_program() {
        use std::process::Stdio;

        let Ok(then) = std::fs::read_to_string(STRAGGLER_FILE) else {
            return;
        };
        let ping = system_program("ping.exe");
        let mut straggler = std::process::Command::new(ping)
            .args(["-n", "60", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start the second process");
        std::fs::write(STRAGGLER_PID_FILE, straggler.id().to_string()).expect("write the pid");
        if then == "wait" {
            straggler.wait().expect("wait");
        }
    }

    #[cfg(windows)]
    fn system_program(name: &str) -> PathBuf {
        let root = ocx_env::SYSTEM_ROOT.get().expect("SystemRoot");
        PathBuf::from(root).join("System32").join(name)
    }

    /// The helper, whose program is [`handover_program`], which then does what `then` says.
    #[cfg(windows)]
    #[expect(clippy::disallowed_types, reason = "the type of the helper")]
    fn straggling_helper(directory: &Path, then: &str) -> std::process::Command {
        std::fs::write(directory.join(STRAGGLER_FILE), then).expect("write the scenario");
        let arguments = [
            "--exact",
            "launch::handover::tests::handover_program",
            "--nocapture",
            "--test-threads=1",
        ];
        write_list(&directory.join(ARGUMENTS_FILE), &arguments.map(OsString::from));
        let program = std::env::current_exe().expect("the test binary");
        let root = ocx_env::SYSTEM_ROOT.get().expect("SystemRoot");
        helper(directory, &program, &[("SystemRoot", &root)])
    }

    /// The second process; ended when dropped.
    #[cfg(windows)]
    struct Straggler(std::os::windows::io::OwnedHandle);

    #[cfg(windows)]
    impl Straggler {
        /// Waits for its id to be written, then opens it.
        #[expect(clippy::disallowed_methods, reason = "a poll loop for a file of another process")]
        fn open(directory: &Path) -> Self {
            use std::os::windows::io::{FromRawHandle as _, OwnedHandle};
            use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};

            let end = std::time::Instant::now() + LIMIT;
            let id = loop {
                let written = std::fs::read_to_string(directory.join(STRAGGLER_PID_FILE));
                if let Some(id) = written.ok().and_then(|text| text.parse::<u32>().ok()) {
                    break id;
                }
                assert!(std::time::Instant::now() < end, "no second process was started");
                std::thread::sleep(std::time::Duration::from_millis(10));
            };
            // SAFETY: plain values; the handle is checked before use.
            let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, id) };
            assert!(!handle.is_null(), "the second process is gone");
            // SAFETY: a valid handle that nothing else owns.
            Self(unsafe { OwnedHandle::from_raw_handle(handle) })
        }

        fn ends_within(&self, limit: std::time::Duration) -> bool {
            use std::os::windows::io::AsRawHandle as _;
            use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
            use windows_sys::Win32::System::Threading::WaitForSingleObject;

            // SAFETY: a valid process handle.
            unsafe { WaitForSingleObject(self.0.as_raw_handle(), limit.as_millis() as u32) == WAIT_OBJECT_0 }
        }
    }

    #[cfg(windows)]
    impl Drop for Straggler {
        fn drop(&mut self) {
            use std::os::windows::io::AsRawHandle as _;
            use windows_sys::Win32::System::Threading::TerminateProcess;

            // SAFETY: a valid process handle; a process that has ended refuses, which is fine.
            unsafe { TerminateProcess(self.0.as_raw_handle(), 0) };
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_process_the_program_leaves_running_stays() {
        let temp = tempfile::tempdir().expect("tempdir");

        let code = finish(
            straggling_helper(temp.path(), "leave")
                .spawn()
                .expect("start the helper"),
        );

        assert_eq!(code, Some(0));
        let straggler = Straggler::open(temp.path());
        assert!(!straggler.ends_within(std::time::Duration::from_secs(2)));
    }

    #[cfg(windows)]
    #[test]
    fn ending_the_waiting_ocx_ends_the_program_and_what_it_started() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut waiting = straggling_helper(temp.path(), "wait")
            .spawn()
            .expect("start the helper");
        let straggler = Straggler::open(temp.path());
        assert!(!straggler.ends_within(std::time::Duration::ZERO), "it runs");

        waiting.kill().expect("end the waiting process alone");
        waiting.wait().expect("wait");

        assert!(straggler.ends_within(LIMIT));
    }

    #[test]
    fn a_program_that_cannot_be_started_is_one_error() {
        let temp = tempfile::tempdir().expect("tempdir");
        #[cfg_attr(not(unix), expect(unused_mut, reason = "only Unix has more damaged forms"))]
        let mut programs = vec![("missing", temp.path().join("gone"))];
        #[cfg(unix)]
        for (case, content, mode) in [
            ("not executable", b"#!/bin/sh\nexit 0\n".as_slice(), 0o644),
            ("no interpreter", b"#!/nonexistent\n", 0o755),
            // No known format: `execvp` would feed it to `sh`.
            ("damaged", b"\x7fEL\x01 garbage\nexit 3\n", 0o755),
        ] {
            let program = temp.path().join(case);
            script(&program, content, mode);
            programs.push((case, program));
        }
        for (case, program) in programs {
            let directory = tempfile::tempdir().expect("tempdir");

            let code = finish(
                helper(directory.path(), &program, &[])
                    .spawn()
                    .expect("start the helper"),
            );

            assert_eq!(code, Some(0), "{case}: nothing was started");
            let (code, message) = failure(directory.path());
            assert_eq!(code, "74", "{case}: {message}");
            let start = format!("cannot start OCX 0.8.3 at {}: ", program.display());
            assert!(message.starts_with(&start), "{case}: {message}");
            let way_out = "(chosen by OCX_USE_VERSION); OCX_USE_VERSION=none runs the installed OCX instead";
            assert!(message.ends_with(way_out), "{case}: {message}");
            assert_eq!(message.lines().count(), 1, "{case}: {message}");
        }
    }

    #[test]
    fn the_installed_ocx_is_no_way_out_of_itself() {
        let temp = tempfile::tempdir().expect("tempdir");
        std::fs::write(temp.path().join(INSTALLED_FILE), "").expect("write the file");

        let command = helper(temp.path(), &temp.path().join("gone"), &[]).spawn();
        assert_eq!(finish(command.expect("start the helper")), Some(0));

        let (code, message) = failure(temp.path());
        assert_eq!(code, "74", "{message}");
        assert!(message.starts_with("cannot start the installed OCX at "), "{message}");
        assert!(message.ends_with("(chosen by OCX_USE_VERSION)"), "{message}");
    }

    #[test]
    fn a_depth_at_the_limit_or_unreadable_starts_nothing() {
        for depth in ["32", "33", "x", ""] {
            let temp = tempfile::tempdir().expect("tempdir");
            let directory = temp.path();

            // A program that is not there: reaching the start would report 74 instead.
            let command = helper(directory, &directory.join("gone"), &[("__OCX_LAUNCHER_DEPTH", depth)]).spawn();
            let code = finish(command.expect("start the helper"));

            assert_eq!(code, Some(0), "{depth:?}");
            let (code, message) = failure(directory);
            assert_eq!(code, "78", "{depth:?}: {message}");
            assert!(message.contains("OCX 0.9.1 to OCX 0.8.3"), "{depth:?}: {message}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_depth_is_raised_by_one_from_nothing_to_the_limit() {
        for (inherited, raised) in [(None, "1"), (Some("31"), "32")] {
            let temp = tempfile::tempdir().expect("tempdir");
            let directory = temp.path();
            let program = directory.join("program");
            script(
                &program,
                b"#!/bin/sh\nprintf %s \"$__OCX_LAUNCHER_DEPTH\" > depth\n",
                0o755,
            );
            let variables: Vec<(&str, &str)> = inherited
                .map(|depth| ("__OCX_LAUNCHER_DEPTH", depth))
                .into_iter()
                .collect();

            let code = finish(
                helper(directory, &program, &variables)
                    .spawn()
                    .expect("start the helper"),
            );

            assert_eq!(code, Some(0));
            assert_eq!(
                std::fs::read_to_string(directory.join("depth")).expect("started"),
                raised
            );
        }
    }

    /// A file written a moment ago can be busy while another process still holds it open for writing.
    #[cfg(target_os = "linux")]
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "holds the file open across the helper's first tries"
    )]
    fn a_program_still_open_for_writing_is_tried_again() {
        let temp = tempfile::tempdir().expect("tempdir");
        let directory = temp.path();
        let program = directory.join("program");
        script(&program, b"#!/bin/sh\nexit 7\n", 0o755);
        let writer = std::fs::OpenOptions::new().append(true).open(&program).expect("open");

        let child = helper(directory, &program, &[]).spawn().expect("start the helper");
        let end = std::time::Instant::now() + LIMIT;
        while !directory.join(HELPER_PID_FILE).exists() {
            assert!(std::time::Instant::now() < end, "the helper did not start");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(writer);

        assert_eq!(finish(child), Some(7));
    }
}
