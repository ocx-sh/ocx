// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The scanner behind the guard that finds every path-typed config field.
//!
//! A `PathBuf` renders as a bare `{"type": "string"}` in the published schema, so the guard reads the field type from
//! source text, never the key name: a name pattern such as `*_dir` misses `profiles`.

/// One path-typed field the scanner found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathField {
    /// The struct that declares the field.
    pub owner: String,
    /// The Rust field name.
    pub name: String,
    /// Whether the field's attributes name `ConfigPath`.
    pub tagged: bool,
}

/// Every `pub` field typed `PathBuf`, `Option<PathBuf>`, `Vec<PathBuf>` or `Option<Vec<PathBuf>>` in a struct whose
/// derive list names `JsonSchema`, read from source text. A field with `#[serde(skip)]` or `#[schemars(skip)]` is not
/// a config key and is left out, as are private fields and the fields of structs that derive no schema.
///
/// Reads the type, never the key name, because a name pattern such as `*_dir` misses `profiles`.
pub fn path_fields(source: &str) -> Vec<PathField> {
    let mut found = Vec::new();
    let mut pending = String::new();
    let mut open_attribute = false;
    let mut current: Option<(String, bool, i32)> = None;

    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        if open_attribute || trimmed.starts_with("#[") {
            pending.push_str(trimmed);
            open_attribute = trimmed.matches('[').count() > trimmed.matches(']').count()
                || (open_attribute && !trimmed.contains(']'));
            continue;
        }
        if let Some((owner, derives_schema, depth)) = current.as_mut() {
            if *depth == 1
                && *derives_schema
                && let Some((name, ty)) = pub_field(trimmed)
                && is_path_type(&ty)
                && !is_skipped(&pending)
            {
                found.push(PathField {
                    owner: owner.clone(),
                    name,
                    tagged: pending.contains("ConfigPath"),
                });
            }
            *depth += trimmed.matches('{').count() as i32 - trimmed.matches('}').count() as i32;
            if *depth <= 0 {
                current = None;
            }
        } else if let Some(name) = struct_name(trimmed) {
            let depth = trimmed.matches('{').count() as i32 - trimmed.matches('}').count() as i32;
            if depth > 0 {
                current = Some((name, pending.contains("JsonSchema"), depth));
            }
        }
        pending.clear();
    }
    found
}

fn struct_name(line: &str) -> Option<String> {
    let rest = line
        .strip_prefix("pub(crate) ")
        .or_else(|| line.strip_prefix("pub "))
        .unwrap_or(line);
    let rest = rest.strip_prefix("struct ")?;
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    Some(rest[..end].to_owned())
}

fn pub_field(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("pub ")?;
    let (name, ty) = rest.split_once(':')?;
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    let ty: String = ty
        .trim()
        .trim_end_matches(',')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    Some((name.to_owned(), ty))
}

fn is_path_type(ty: &str) -> bool {
    let ty = ty.replace("std::path::", "");
    matches!(
        ty.as_str(),
        "PathBuf" | "Option<PathBuf>" | "Vec<PathBuf>" | "Option<Vec<PathBuf>>"
    )
}

/// `#[serde(skip)]` or `#[schemars(skip)]`, as a whole list item: `skip_serializing` is not a skip.
fn is_skipped(attributes: &str) -> bool {
    ["#[serde(", "#[schemars("].iter().any(|opener| {
        attributes.split(opener).skip(1).any(|tail| {
            let list = tail.split(")]").next().unwrap_or_default();
            list.split(',').any(|item| item.trim() == "skip")
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_reads_types_scopes_and_skips() {
        let source = r#"
#[derive(Debug, Clone, schemars::JsonSchema)]
pub struct Shown {
    /// doc with {braces
    #[schemars(with = "ConfigPath")]
    pub tagged: Option<PathBuf>,
    pub bare: Vec<PathBuf>,
    #[serde(skip)]
    pub skipped: PathBuf,
    #[serde(default, skip_serializing)]
    pub half_skip: Option<Vec<PathBuf>>,
    pub text: String,
    private: PathBuf,
}

#[derive(Debug)]
pub struct NoSchema {
    pub hidden: PathBuf,
}
"#;
        let fields = path_fields(source);
        let names: Vec<(&str, bool)> = fields.iter().map(|f| (f.name.as_str(), f.tagged)).collect();
        assert_eq!(names, vec![("tagged", true), ("bare", false), ("half_skip", false)]);
    }
}
