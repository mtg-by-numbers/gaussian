//! `gx-front`: Oracle text to IR.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod census;
pub mod inflate;
pub mod json;
pub mod lower;
pub mod ogram;
pub mod readings;
pub mod sha256;
