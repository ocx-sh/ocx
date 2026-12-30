// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! The limit keys a store's config section shares.

use std::path::Path;

use ocx_util::value_format::{DurationValue, PruneInterval, SizeValue};
use serde::de::DeserializeOwned;

use crate::update::{Rejected, Setting};

/// A limit that must not be zero: a `max_age` or `max_size` of zero would let a prune remove everything.
pub trait NonZeroLimit: Copy {
    /// The limit, or `None` when it is zero.
    fn above_zero(self) -> Option<Self>;
}

impl NonZeroLimit for DurationValue {
    fn above_zero(self) -> Option<Self> {
        (!self.get().is_zero()).then_some(self)
    }
}

impl NonZeroLimit for SizeValue {
    fn above_zero(self) -> Option<Self> {
        (self.get() != 0).then_some(self)
    }
}

/// The limits of one store as configured; a value that cannot be used is kept as rejected.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RetentionConfig {
    /// Longest time since the last use.
    pub max_age: Option<Setting<DurationValue>>,
    /// Most bytes the store may take.
    pub max_size: Option<Setting<SizeValue>>,
    /// How often an install prunes.
    pub prune_interval: Option<Setting<PruneInterval>>,
}

impl RetentionConfig {
    /// Reads the three keys as written; never fails, a value that cannot be used is kept as rejected.
    pub(crate) fn from_values(
        max_age: Option<toml::Value>,
        max_size: Option<toml::Value>,
        prune_interval: Option<toml::Value>,
    ) -> Self {
        Self {
            max_age: max_age.map(|value| setting(&value, DurationValue::above_zero)),
            max_size: max_size.map(|value| setting(&value, SizeValue::above_zero)),
            prune_interval: prune_interval.map(|value| setting(&value, Some)),
        }
    }

    /// Records `path` as the origin of every rejected value, so the warning names the file.
    pub fn set_origin(&mut self, path: &Path) {
        let rejected = [
            self.max_age.as_mut().and_then(|setting| setting.as_mut().err()),
            self.max_size.as_mut().and_then(|setting| setting.as_mut().err()),
            self.prune_interval.as_mut().and_then(|setting| setting.as_mut().err()),
        ];
        for rejected in rejected.into_iter().flatten() {
            rejected.origin = Some(path.to_path_buf());
        }
    }

    /// Merge `other` into `self`; each key a higher tier sets replaces the lower tier's value.
    pub fn merge(&mut self, other: RetentionConfig) {
        self.max_age = other.max_age.or(self.max_age.take());
        self.max_size = other.max_size.or(self.max_size.take());
        self.prune_interval = other.prune_interval.or(self.prune_interval.take());
    }
}

fn setting<T: DeserializeOwned>(value: &toml::Value, accept: impl FnOnce(T) -> Option<T>) -> Setting<T> {
    T::deserialize(value.clone())
        .ok()
        .and_then(accept)
        .ok_or_else(|| Rejected::new(value))
}
