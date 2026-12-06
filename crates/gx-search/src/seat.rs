//! `gx-search::seat`: one search seat for every driver (the pair arm, the run
//! file's seat, the hosted seat).
//!
//! Design: the search seat's roles and layers in
//! [runs/README.md](../../../runs/README.md#search-seat-roles-and-layers);
//! what a seat may know in [12-state-blob.md](../../../docs/hld/12-state-blob.md)
//! ("Redact"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Built so far: [`keys`], the one table of a search seat's keys (the drivers'
//! parsers move onto it one at a time), and [`root`], the seat root, the one
//! read of the true store a search is to make, cut down to what the searching
//! seat may know: the tree and the flat search read the true root through it
//! only, and deal every world from it. The seat itself and its roles are
//! proposed, not built.

pub mod keys;
pub mod root;
