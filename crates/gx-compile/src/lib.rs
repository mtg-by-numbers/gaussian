//! `gx-compile`: card IR to the program.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod casting;
pub mod cda;
pub mod class;
pub mod cmdr;
pub mod costred;
pub mod cycling;
pub mod discard;
pub mod dmgtrig;
pub mod effects;
pub mod enter;
pub mod family;
pub mod filter;
pub mod keyword;
pub mod layout;
pub mod link;
pub mod mech;
pub mod pay;
pub mod proto;
pub mod routine;
pub mod rule;
pub mod statics;
pub mod tokens;
pub mod walk;
