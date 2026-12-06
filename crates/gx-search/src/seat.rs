//! `gx-search::seat`: one search seat for every driver (the pair arm, the run
//! file's seat, the hosted seat).
//!
//! Design: the search seat's roles and layers in
//! [runs/README.md](../../../runs/README.md#search-seat-roles-and-layers); module map row in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Built so far: [`keys`], the one table of a search seat's keys; the drivers'
//! parsers move onto it one at a time. The seat itself, its roles and its
//! fence on the true store are proposed, not built.

pub mod keys;
