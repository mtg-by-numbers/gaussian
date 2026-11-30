//! `gx-ir`: the typed IR.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod ability;
pub mod arith;
pub mod card;
pub mod casting;
pub mod cda;
pub mod change;
pub mod continuous;
pub mod cost;
pub mod costred;
pub mod discard;
pub mod dmgtrig;
pub mod effect;
pub mod enter;
pub mod filter;
pub mod flow;
pub mod keyword;
pub mod library;
pub mod mana;
pub mod modal;
pub mod pay;
pub mod players;
pub mod rule;
pub mod scoped;
pub mod statics;
pub mod tokens;
pub mod value;
