//! `gx-compile`: card IR to the program.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod cmdr;
pub mod costred;
pub mod effects;
pub mod enter;
pub mod family;
pub mod filter;
pub mod keyword;
pub mod layout;
pub mod link;
pub mod mech;
pub mod routine;
pub mod statics;
pub mod tokens;
pub mod walk;
