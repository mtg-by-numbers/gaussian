//! The groups [`Program`](super::Program)'s trait body is assembled from.
//!
//! `Program` is one trait with hundreds of implementors, so it cannot be split
//! into supertraits without editing each of them. Its body is instead built from
//! per-area groups: each file here holds a `macro_rules! items` of trait method
//! declarations (docs and default bodies), and `part.rs`'s trait body invokes
//! each as `program::<name>::items!();`. Paths in a group resolve where the trait
//! is declared, so the names `part.rs` imports work unchanged. Every method
//! keeps a default body (only `face` is required) and a line in `forward_program!`
//! (`part/forward.rs`); `tests/program_forward.rs` reads these files to check both.

pub(in crate::ce::part) mod casting;
pub(in crate::ce::part) mod counters;
pub(in crate::ce::part) mod levels;
pub(in crate::ce::part) mod mana;
pub(in crate::ce::part) mod modes;
pub(in crate::ce::part) mod protection;
pub(in crate::ce::part) mod repl;
pub(in crate::ce::part) mod zones;
