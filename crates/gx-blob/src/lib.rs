//! `gx-blob`: the canonical state blob.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod canon;
pub mod codec;
pub mod diff;
pub mod redact;
pub mod schema;
