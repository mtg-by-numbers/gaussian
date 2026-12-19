"""Every crate's `test_sources`, for the census check (`//tools/build:census_data_test`).

`gx_tests` (tests.bzl) declares `//crates/<name>:test_sources` in each crate: the
crate's BUILD file and its `tests/**/*.rs`, the two things the census check
reads. The check depends on this list, so Bazel reruns it on the pull request
that adds a test file (a review of #1836/#1845 and #1857/#1863: the check was
only run once and every later pull request got the cached pass).

A glob cannot cross a package boundary (`crates/<name>` is a package), so the
list is here; a crate that is on disk and not here fails
`census_data_test.py::test_every_crate_is_listed_for_the_check`. A new crate
adds its line, beside its `gx_tests(lib = ...)` call.
"""

CRATE_TEST_SOURCES = [
    "//crates/gx-alloc:test_sources",
    "//crates/gx-bench:test_sources",
    "//crates/gx-blob:test_sources",
    "//crates/gx-client:test_sources",
    "//crates/gx-compile:test_sources",
    "//crates/gx-core:test_sources",
    "//crates/gx-encode:test_sources",
    "//crates/gx-front:test_sources",
    "//crates/gx-infer:test_sources",
    "//crates/gx-ir:test_sources",
    "//crates/gx-log:test_sources",
    "//crates/gx-oracle:test_sources",
    "//crates/gx-policy:test_sources",
    "//crates/gx-prog:test_sources",
    "//crates/gx-run:test_sources",
    "//crates/gx-scenario:test_sources",
    "//crates/gx-search:test_sources",
    "//crates/gx-server:test_sources",
    "//crates/gx-simd:test_sources",
    "//crates/gx-state:test_sources",
    "//crates/gx-train:test_sources",
    "//crates/gx-view:test_sources",
    "//crates/gx-web:test_sources",
]

# Each crate's `src_files` (`gx_tests`): `gx-core`'s `marks_registry` scan reads
# every crate's sources as data, so it runs under Bazel with no Cargo step.
CRATE_SRC_FILES = [
    "//crates/gx-alloc:src_files",
    "//crates/gx-bench:src_files",
    "//crates/gx-blob:src_files",
    "//crates/gx-client:src_files",
    "//crates/gx-compile:src_files",
    "//crates/gx-core:src_files",
    "//crates/gx-encode:src_files",
    "//crates/gx-front:src_files",
    "//crates/gx-infer:src_files",
    "//crates/gx-ir:src_files",
    "//crates/gx-log:src_files",
    "//crates/gx-oracle:src_files",
    "//crates/gx-policy:src_files",
    "//crates/gx-prog:src_files",
    "//crates/gx-run:src_files",
    "//crates/gx-scenario:src_files",
    "//crates/gx-search:src_files",
    "//crates/gx-server:src_files",
    "//crates/gx-simd:src_files",
    "//crates/gx-state:src_files",
    "//crates/gx-train:src_files",
    "//crates/gx-view:src_files",
    "//crates/gx-web:src_files",
]
