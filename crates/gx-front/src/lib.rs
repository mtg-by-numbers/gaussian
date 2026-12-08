//! `gx-front`: Oracle text to IR.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod census;
pub mod fields;
pub mod inflate;
pub mod json;
pub mod lower;
pub mod ogram;
pub mod readings;
pub mod sha256;
pub mod toggle;

/// The IR the lowering produces, for callers that read lowered cards
/// without their own `gx-ir` edge.
pub use gx_ir as ir;
