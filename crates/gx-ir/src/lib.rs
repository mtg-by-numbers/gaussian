//! `gx-ir`: the typed IR.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod ability;
pub mod card;
pub mod change;
pub mod continuous;
pub mod cost;
pub mod effect;
pub mod filter;
pub mod keyword;
pub mod statics;
pub mod tokens;
pub mod value;
