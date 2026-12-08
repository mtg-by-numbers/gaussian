//! `gx-oracle`: canonical decision vocabulary and parity trace for cross-engine runs.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod canon;
pub mod trace;
pub mod vizier;
