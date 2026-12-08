//! `gx-oracle`: exporters to the state blob and cross-engine runs.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod canon;
pub mod differ;
pub mod forge;
pub mod gorge;
pub mod harness;
pub mod phase;
pub mod trace;
pub mod vizier;
pub mod xmage;
