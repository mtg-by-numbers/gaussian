//! `gx-alloc`: allocation sign-off and memory pools.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Every test and bench binary installs [`check::Checking`] with [`install!`].
//! On a thread armed with [`check::arm`], an allocation outside an
//! [`alloc_scope!`] whose id is listed in `alloc/signoffs.toml` fails the test.

#![deny(unsafe_code)]

pub mod check;
pub mod pool;
