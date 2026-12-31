// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Test seam: one line for each start of `ocx`, so a test can count the starts.

/// How many arguments a line keeps: enough to tell a version query and the command apart.
#[cfg(any(test, feature = "__testing"))]
const WORDS: usize = 8;

/// Appends the line of this start to the file `__OCX_TESTING_START_LOG` names, when it is set.
///
/// The line holds process id, version, real path of the program, handover marker and first arguments, separated by
/// tabs. A build without `__testing` does nothing.
pub fn record_start() {
    #[cfg(any(test, feature = "__testing"))]
    if let Some(log) = ocx_env::__OCX_TESTING_START_LOG.get_os()
        && let Err(error) = append(std::path::Path::new(&log), &line())
    {
        eprintln!("cannot write the start log: {error}");
    }
}

#[cfg(any(test, feature = "__testing"))]
fn line() -> Vec<u8> {
    // Linux names the real file, macOS and Windows the path as started.
    let program = std::env::current_exe().unwrap_or_default();
    let mut fields: Vec<std::ffi::OsString> = vec![
        std::process::id().to_string().into(),
        crate::app::version().into(),
        dunce::canonicalize(&program).unwrap_or(program).into(),
        ocx_env::__OCX_HANDOVER.get_os().unwrap_or_default(),
    ];
    fields.extend(std::env::args_os().skip(1).take(WORDS));

    let mut line = Vec::new();
    for field in &fields {
        // Tabs separate the fields and a newline ends the line, so neither may stand inside one.
        line.extend(field.as_encoded_bytes().iter().map(|&byte| match byte {
            b'\t' | b'\n' | b'\r' => b' ',
            other => other,
        }));
        line.push(b'\t');
    }
    line.pop();
    line.push(b'\n');
    line
}

#[cfg(any(test, feature = "__testing"))]
fn append(log: &std::path::Path, line: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    // One write to a file opened for appending, so lines of processes that start at once stay whole.
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?
        .write_all(line)
}
