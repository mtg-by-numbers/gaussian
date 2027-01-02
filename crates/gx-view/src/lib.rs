//! `gx-view`: derived views, refreshed on read while dirty.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Core crate: `no_std` and never links `alloc` (14-speed-alloc, invariants).

#![no_std]
#![forbid(unsafe_code)]

pub mod act_sets;
pub mod attraction;
pub mod cast_cand;
pub mod ce;
pub mod chars;
pub mod derive;
pub mod emblem;
pub mod mana_potential;
pub mod repl_index;
pub mod sba_cand;
pub mod seat_view;
pub mod trig_index;
