//! `gx-prog`: the immutable program: ops, card definitions, static tables, filters, formats.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Core crate: `no_std` and never links `alloc` (14-speed-alloc, invariants).

#![no_std]
#![forbid(unsafe_code)]

pub mod again;
pub mod cant_have;
pub mod card;
pub mod casting;
pub mod cda;
pub mod chosen;
pub mod combat;
pub mod cond_tree;
pub mod copy;
pub mod costmod;
pub mod count;
pub mod delayed;
pub mod dungeon;
pub mod enter;
pub mod filter;
pub mod flex_leg;
pub mod format;
pub mod keyword_set;
pub mod mana_only;
pub mod mana_rider;
pub mod op;
pub mod part;
pub mod player_rule;
pub mod rare;
pub mod repl;
pub mod side;
pub mod spell;
pub mod spell_legs;
pub mod static_cond;
pub mod sticker;
pub mod subtype_kinds;
pub mod table;
pub mod touch;
