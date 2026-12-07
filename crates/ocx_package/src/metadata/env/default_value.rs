// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

use serde::{Deserialize, Serialize};

/// A default-type environment variable.
///
/// A default variable supplies a value only when the variable is unset; an
/// empty value counts as set. Interpolation tokens in `value` are replaced at
/// resolution time.
#[derive(Debug, Clone, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub struct DefaultValue {
    /// The value template, used only when the variable is unset; an empty value counts as set. `${self.installPath}`, or its
    /// alias `${installPath}`, is this package's content directory, `${deps.NAME.installPath}` a declared
    /// dependency's, and `${self.env.KEY}` the resolved value of a variable declared earlier in this same
    /// list. Append `:native` or `:posix` to pick the path style. Every other `${...}` is rejected; write
    /// `$${` for a literal `${`.
    pub value: String,
}
