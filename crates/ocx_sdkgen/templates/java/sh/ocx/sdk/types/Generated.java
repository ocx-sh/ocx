// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.types;

/**
 * Marks emitted code so that coverage tooling skips it. Class retention is the one JaCoCo reads, and it needs no
 * extra module.
 */
@java.lang.annotation.Retention(java.lang.annotation.RetentionPolicy.CLASS)
@java.lang.annotation.Target({java.lang.annotation.ElementType.TYPE, java.lang.annotation.ElementType.METHOD})
@interface Generated {
}
