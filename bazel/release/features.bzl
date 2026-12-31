"""`testing_features`: the `crate_features` of a crate that has test-only features.

A release build (`--define=ocx_provenance=release`) must not carry test seams, so
every crate in the shipped binary's closure drops its `__testing` feature (and
`__test_scaffolding`, where it has one) under the same switch that stamps the
provenance. One list per crate, spelled once here: `rust_library` and its
`rust_doc_test` both call it, because `bazel:build:drift` compares the two.
"""

visibility(["//", "//crates/..."])

# Every test-only switch a crate may declare. The rustdoc aspect leaves these out, as `cargo doc --no-deps` does.
TEST_ONLY_FEATURES = ["__next", "__testing", "__test_scaffolding"]

def testing_features(*extra):
    """The features every non-release build compiles in; none under the release define.

    Args:
        *extra: further test-only features, sorted before `__testing`.

    Returns:
        A select over `//bazel/release:stamped`.
    """
    return select({
        "//bazel/release:stamped": [],
        "//conditions:default": list(extra) + ["__testing"],
    })
