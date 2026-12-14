// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Flags that also bind a dotted config key, as `(flag, config key)` rows.

/// Empty until a flag binds a config key.
pub static CONFIG_KEYS: &[(&str, &str)] = &[];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_flag_binds_a_config_key_yet() {
        assert!(CONFIG_KEYS.is_empty());
    }
}
