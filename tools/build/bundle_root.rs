//! The crate root of every Bazel integration-test binary (`gx_tests`,
//! tools/build/tests.bzl): the checking allocator once for the whole binary,
//! then one module per `tests/<name>.rs` of the target. Each file's own
//! `gx_alloc::install!()` declares nothing. Cargo's root of the same files is
//! the crate's `tests/main.rs`.
#![forbid(unsafe_code)]
// A helper module two files of the bundle include is each one's own copy (tests/main.rs).
#![allow(clippy::duplicate_mod)]

::gx_alloc::install!(root);
::gx_bundle::mods!();
