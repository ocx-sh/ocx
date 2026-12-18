// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

package sh.ocx.sdk.types;

import org.jspecify.annotations.Nullable;

/** Collects the RFC 6901 pointers of the values that landed in an unknown arm. */
final class Unknowns {
    private final String pointer;
    private final java.util.List<String> found;

    Unknowns() {
        this("", new java.util.ArrayList<>());
    }

    private Unknowns(String pointer, java.util.List<String> found) {
        this.pointer = pointer;
        this.found = found;
    }

    /** Walks {@code value}, which sits at {@code name} below this value: a model, or a list or map of them. */
    void field(String name, @Nullable Object value) {
        if (value != null) {
            descend(name).visit(value);
        }
    }

    /** Records the pointer of this value. */
    void here() {
        found.add(pointer);
    }

    /** The walker for the child at {@code segment}, which is escaped as RFC 6901 requires. */
    Unknowns descend(String segment) {
        return new Unknowns(pointer + "/" + Wire.escape(segment), found);
    }

    /** Every recorded pointer, ordered as UTF-8 bytes order them, the order the Rust SDK sorts in. */
    java.util.List<String> pointers() {
        java.util.List<String> sorted = new java.util.ArrayList<>(found);
        sorted.sort(Unknowns::compare);
        return java.util.Collections.unmodifiableList(sorted);
    }

    private void visit(Object value) {
        if (value instanceof Model model) {
            model.walk(this);
        } else if (value instanceof java.util.List<?> list) {
            for (int i = 0; i < list.size(); i++) {
                field(Integer.toString(i), list.get(i));
            }
        } else if (value instanceof java.util.Map<?, ?> map) {
            for (java.util.Map.Entry<?, ?> entry : map.entrySet()) {
                field(String.valueOf(entry.getKey()), entry.getValue());
            }
        }
    }

    private static int compare(String left, String right) {
        int l = 0;
        int r = 0;
        while (l < left.length() && r < right.length()) {
            int a = left.codePointAt(l);
            int b = right.codePointAt(r);
            if (a != b) {
                return Integer.compare(a, b);
            }
            l += Character.charCount(a);
            r += Character.charCount(b);
        }
        return Integer.compare(left.length() - l, right.length() - r);
    }
}
