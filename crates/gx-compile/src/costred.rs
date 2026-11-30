//! `gx-compile::costred`: static abilities that change what spells cost
//! (CR 601.2f, 118.7) as the face's cost modifier rows
//! (`gx_prog::costmod::CostMod`).
//!
//! A stub: an `Ability::CostMod` refuses `engine:cost modifier` until the
//! costred family brief fills this file (the lowering lowers none yet, so
//! no card reaches it), and [`Rows`] stays empty.

use crate::filter::{Refusal, Subtypes};
use gx_ir::costred::CostMod;

/// A face's cost modifier rows; empty until the costred family fills them.
#[derive(Clone, Debug, Default)]
pub struct Rows {}

/// Compiles the cost modifier `m` into `rows`; refused
/// `engine:cost modifier` for now.
pub fn row(m: &CostMod, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let _ = (m, st, rows);
    Err("engine:cost modifier".into())
}
