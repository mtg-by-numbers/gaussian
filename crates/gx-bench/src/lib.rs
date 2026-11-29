//! `gx-bench`: instruction counts per transition.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod suite;
pub mod transition;
