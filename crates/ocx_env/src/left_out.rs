// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Variables that the download ahead of a handover reads as not set.

use std::sync::{PoisonError, RwLock};

use crate::{InvalidEnv, OnInvalid, all};

static NAMES: RwLock<Vec<&'static str>> = RwLock::new(Vec::new());

/// Whether a live [`LeftOut`] holds `name`.
pub(crate) fn contains(name: &str) -> bool {
    NAMES.read().unwrap_or_else(PoisonError::into_inner).contains(&name)
}

/// The variables this process reads as not set until this value is dropped, because it cannot read them.
///
/// An installed OCX fetches later versions, whose variables may hold values it does not know. The real
/// environment stays as it is, so the started version reads every value itself. One at a time.
#[derive(Debug, Default)]
#[must_use = "dropping it makes the variables readable again"]
pub struct LeftOut(());

impl LeftOut {
    /// Leaves the variable out that `invalid` names.
    ///
    /// # Errors
    ///
    /// `invalid` again unless the declaration is [`OnInvalid::ErrorInCommand`], or when leaving it out did not help.
    pub fn add(&mut self, invalid: InvalidEnv) -> Result<(), InvalidEnv> {
        let Some(var) = all().find(|var| var.name == invalid.key) else {
            return Err(invalid);
        };
        match var.on_invalid {
            OnInvalid::ErrorAlways | OnInvalid::Default => Err(invalid),
            OnInvalid::ErrorInCommand if contains(var.name) => Err(invalid),
            OnInvalid::ErrorInCommand => {
                NAMES.write().unwrap_or_else(PoisonError::into_inner).push(var.name);
                Ok(())
            }
        }
    }
}

impl Drop for LeftOut {
    fn drop(&mut self) {
        NAMES.write().unwrap_or_else(PoisonError::into_inner).clear();
    }
}
