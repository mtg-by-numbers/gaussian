//! The tree searcher, compiled into the duplicate-rollout measure.
//!
//! `tree/select.rs` is the crate's own `select` module with one method
//! appended (see its header); this module is the parent it expects, with the
//! crate's `key`, `macros`, `node` and `Outcome` re-exported so that the
//! included `super::` paths land on the crate's types — an edge key and a
//! candidate are then the library's, which is what lets the recorder hand its
//! `Outcome` straight to the comparison in `super::assert_tree_faithful`.

pub use gx_search::tree::{Outcome, key, macros, node};

#[path = "tree/select.rs"]
#[allow(dead_code)]
pub mod select;
pub use select::Searcher;
