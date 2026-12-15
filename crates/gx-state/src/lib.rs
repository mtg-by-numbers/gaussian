//! `gx-state`: store and derived layouts, facets, event kinds, emit, journal, rng (D3).
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Core crate: `no_std` and never links `alloc` (14-speed-alloc, invariants).

#![no_std]
#![forbid(unsafe_code)]

pub mod event;
pub mod facts;
pub mod fork;
pub mod free_scan;
pub mod journal;
#[doc(hidden)]
pub mod mutant;
pub mod nest;
pub mod play;
pub mod rng;
pub mod scratch;
pub mod store;
pub mod zone;
