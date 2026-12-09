// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use std::path::PathBuf;

use ocx_oci::layer_ref::LayerRef;
use ocx_util::fs::{BoundedReadError, read_bounded_async};
use tokio::io::AsyncReadExt as _;

use crate::error::LayerListError;

/// The largest a layer list may be, from a file or from stdin.
const MAX_LAYER_LIST_BYTES: u64 = 1024 * 1024;

/// Layers read from a list, appended to the positional ones.
#[derive(clap::Args, Clone, Debug, Default)]
pub struct LayersFrom {
    /// Read more layers from a file, or from stdin with `-`.
    ///
    /// The list is UTF-8, one layer per line, each line written as a
    /// positional layer, layout tail included. Blank lines are skipped and
    /// commas do not separate layers. Listed layers follow the positional
    /// ones, in file order. `-` reads the list from stdin. A line that is not
    /// a layer exits 65; an unreadable or oversized list (over 1 MiB) exits 74.
    #[clap(long = "layers-from", value_name = "PATH|-")]
    layers_from: Option<PathBuf>,
}

impl LayersFrom {
    /// Whether the list comes from stdin, so a command can refuse a second stdin reader.
    pub fn reads_stdin(&self) -> bool {
        self.layers_from.as_deref().is_some_and(|p| p.as_os_str() == "-")
    }

    /// The positional layers followed by the listed ones; reads nothing when the flag is absent.
    ///
    /// # Errors
    /// When the list cannot be read (74) or does not parse (65).
    pub async fn extend(&self, positional: &[LayerRef]) -> anyhow::Result<Vec<LayerRef>> {
        let mut layers = positional.to_vec();
        let Some(path) = &self.layers_from else {
            return Ok(layers);
        };
        let (bytes, name) = if self.reads_stdin() {
            (read_stdin().await?, "<stdin>".to_string())
        } else {
            let bytes = read_bounded_async(path, MAX_LAYER_LIST_BYTES)
                .await
                .map_err(|error| list_read_error(path, error))?;
            (bytes, path.display().to_string())
        };
        let listed = parse_layer_list(&bytes)
            .map_err(|error| anyhow::Error::new(error).context(format!("reading layer list {name}")))?;
        layers.extend(listed);
        Ok(layers)
    }
}

fn list_read_error(path: &std::path::Path, error: BoundedReadError) -> anyhow::Error {
    let io = match error {
        BoundedReadError::Io { source, .. } => source,
        refusal => std::io::Error::other(refusal),
    };
    anyhow::Error::new(ocx_util::error::FileError::new(path, io))
        .context(format!("reading layer list {}", path.display()))
}

async fn read_stdin() -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    // One byte past the cap tells an oversized stream from one that fits exactly.
    tokio::io::stdin()
        .take(MAX_LAYER_LIST_BYTES + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(stdin_error)?;
    if bytes.len() as u64 > MAX_LAYER_LIST_BYTES {
        return Err(stdin_error(std::io::Error::other(format!(
            "larger than {MAX_LAYER_LIST_BYTES} bytes"
        ))));
    }
    Ok(bytes)
}

fn stdin_error(error: std::io::Error) -> anyhow::Error {
    anyhow::Error::new(ocx_util::error::FileError::new("<stdin>", error)).context("reading layer list <stdin>")
}

/// Parse a layer list: one layer per line, in the positional syntax.
///
/// # Errors
/// On UTF-16 or non-UTF-8 bytes, or the first line that holds a control character or is not a
/// layer reference.
fn parse_layer_list(bytes: &[u8]) -> Result<Vec<LayerRef>, LayerListError> {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return Err(LayerListError::Utf16);
    }
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| LayerListError::NotUtf8)?;
    text.split('\n')
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| {
            let line = line.trim();
            // UTF-16 without a byte order mark shows as NULs and CR-only line ends as an inner CR;
            // without this the line fails later as a missing file, with no line number.
            if line.contains(char::is_control) {
                return Err(LayerListError::ControlCharacter { line: index + 1 });
            }
            line.parse::<LayerRef>().map_err(|source| LayerListError::BadLine {
                line: index + 1,
                source,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser as _;

    fn shown(layers: &[LayerRef]) -> Vec<String> {
        layers.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn lf_and_crlf_give_the_same_list() {
        let lf = parse_layer_list(b"./a.tar.gz\n./b.tar.gz\n").unwrap();
        let crlf = parse_layer_list(b"./a.tar.gz\r\n./b.tar.gz\r\n").unwrap();
        assert_eq!(shown(&lf), shown(&crlf));
        assert_eq!(lf.len(), 2);
    }

    #[test]
    fn utf8_bom_is_dropped() {
        let layers = parse_layer_list(b"\xEF\xBB\xBF./a.tar.gz\r\n").unwrap();
        assert_eq!(shown(&layers), shown(&parse_layer_list(b"./a.tar.gz").unwrap()));
    }

    #[test]
    fn utf16_marks_are_refused() {
        for bom in [[0xFF, 0xFE], [0xFE, 0xFF]] {
            assert!(matches!(parse_layer_list(&bom), Err(LayerListError::Utf16)));
        }
    }

    #[test]
    fn invalid_utf8_is_refused() {
        assert!(matches!(
            parse_layer_list(b"./a\xFF.tar.gz"),
            Err(LayerListError::NotUtf8)
        ));
    }

    #[test]
    fn blank_and_whitespace_lines_are_skipped() {
        let layers = parse_layer_list(b"\n  \t \n./a.tar.gz\n\n   ./b.tar.gz  \n").unwrap();
        assert_eq!(layers.len(), 2);
    }

    #[test]
    fn layout_tail_with_comma_is_one_layer() {
        let layers = parse_layer_list(b"./libs.tar.gz:strip=1,prefix=share\n").unwrap();
        assert_eq!(layers.len(), 1);
    }

    #[test]
    fn bad_line_reports_its_one_based_number() {
        let error = parse_layer_list(b"./a.tar.gz\n\n./a.tar.gz:strip=x\n").unwrap_err();
        assert!(matches!(error, LayerListError::BadLine { line: 3, .. }), "{error:?}");
    }

    #[test]
    fn a_control_character_in_a_line_is_refused_with_its_number() {
        for bytes in [&b"./a.tar.gz\n.\0/\0b\0\n"[..], b"./a.tar.gz\r./b.tar.gz\n"] {
            let error = parse_layer_list(bytes).unwrap_err();
            assert!(matches!(error, LayerListError::ControlCharacter { .. }), "{error:?}");
        }
        let error = parse_layer_list(b"./a.tar.gz\n./b\0.tar.gz\n").unwrap_err();
        assert!(
            matches!(error, LayerListError::ControlCharacter { line: 2 }),
            "{error:?}"
        );
    }

    #[test]
    fn empty_input_is_an_empty_list() {
        assert!(parse_layer_list(b"").unwrap().is_empty());
    }

    #[derive(clap::Parser)]
    struct Harness {
        #[clap(flatten)]
        layers_from: LayersFrom,
    }

    #[tokio::test]
    async fn extend_puts_positionals_first() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("layers.txt");
        std::fs::write(&list, "./b.tar.gz\n").unwrap();
        let harness = Harness::parse_from(["x", "--layers-from", list.to_str().unwrap()]);
        let positional = vec!["./a.tar.gz".parse::<LayerRef>().unwrap()];
        let all = harness.layers_from.extend(&positional).await.unwrap();
        assert_eq!(shown(&all), ["./a.tar.gz", "./b.tar.gz"]);
    }

    #[tokio::test]
    async fn absent_flag_returns_positionals_unread() {
        let harness = Harness::parse_from(["x"]);
        let positional = vec!["./a.tar.gz".parse::<LayerRef>().unwrap()];
        assert_eq!(
            shown(&harness.layers_from.extend(&positional).await.unwrap()),
            ["./a.tar.gz"]
        );
        assert!(!harness.layers_from.reads_stdin());
    }

    #[test]
    fn dash_reads_stdin() {
        assert!(
            Harness::parse_from(["x", "--layers-from", "-"])
                .layers_from
                .reads_stdin()
        );
    }

    #[tokio::test]
    async fn missing_path_maps_to_the_io_error() {
        let harness = Harness::parse_from(["x", "--layers-from", "/nonexistent/ocx-layers.txt"]);
        let error = harness.layers_from.extend(&[]).await.unwrap_err();
        assert_eq!(crate::exit::classify_error(error.as_ref()), ocx_exit::ExitCode::IoError);
    }

    #[tokio::test]
    async fn bad_list_exits_65() {
        let dir = tempfile::tempdir().unwrap();
        let list = dir.path().join("layers.txt");
        std::fs::write(&list, "./a.tar.gz:strip=x\n").unwrap();
        let harness = Harness::parse_from(["x", "--layers-from", list.to_str().unwrap()]);
        let error = harness.layers_from.extend(&[]).await.unwrap_err();
        assert_eq!(
            crate::exit::classify_error(error.as_ref()),
            ocx_exit::ExitCode::DataError
        );
    }
}
