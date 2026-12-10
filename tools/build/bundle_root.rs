//! The crate root of a bundled integration-test binary (`gx_tests`,
//! tools/build/tests.bzl): the checking allocator once for the whole binary,
//! then one module per `tests/<name>.rs` of the bundle. The bundle compiles
//! with `--cfg gx_bundle`, under which each file's own `gx_alloc::install!()`
//! declares nothing.
#![forbid(unsafe_code)]

::gx_alloc::install!(bundle);
::gx_bundle::mods!();
