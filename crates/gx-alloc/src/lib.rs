//! `gx-alloc`: allocation sign-off and memory pools.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Every test and bench binary installs [`check::Checking`] with [`install!`]`(root)`.
//! On a thread armed with [`check::arm`], an allocation outside an
//! [`alloc_scope!`] whose id is listed in `alloc/signoffs.toml` fails the test.
//! The [`pool`] types allocate only inside the scope they are built with, each
//! in its own arena (a jemalloc arena with the `jemalloc` feature).

#![deny(unsafe_code)]

pub mod check;
// je is FFI to jemalloc: every item calls C, each block with its SAFETY note.
#[cfg(feature = "jemalloc")]
#[allow(unsafe_code)]
mod je;
pub mod pool;

/// The backing allocator under [`check::Checking`]: `"jemalloc"` with the
/// `jemalloc` feature (binaries), else `"system"` (tests).
pub const BACKEND: &str = if cfg!(feature = "jemalloc") {
    "jemalloc"
} else {
    "system"
};
