//! `gx-search`: search.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod batched;
pub mod clair;
pub mod determinise;
pub mod eval;
pub mod fork;
pub mod playout;
pub mod pvs;
pub mod seat;
pub mod sim;
pub mod tree;
