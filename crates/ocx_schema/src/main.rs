// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Generates JSON Schemas for OCX types and writes them to stdout.

use ocx_schema::schema_for;

#[expect(
    clippy::disallowed_methods,
    reason = "a build-time generator binary: it exits with its own status, no runtime to unwind"
)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("docs") {
        std::process::exit(ocx_schema::docs::run_cli(&args[1..]));
    }
    let schema_type = std::env::args().nth(1).unwrap_or_else(|| "metadata".to_string());

    match schema_for(&schema_type) {
        Some(json) => println!("{json}"),
        None => {
            eprintln!(
                "Unknown schema type: {schema_type}. Published: metadata, config, config-v2, project, project-lock, patch, patch-v2, reports, execution-record, vendor-manifest, errors. Golden only: cli, cli-schema, surface, index"
            );
            std::process::exit(1);
        }
    }
}
