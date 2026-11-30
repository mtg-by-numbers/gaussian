//! `gx-compile::enter`: how a permanent enters the battlefield (CR 614.1c,
//! 614.12) as the face's entry rows (`gx_prog::enter::Entry`).
//!
//! A stub: an `Ability::Enter` refuses `engine:enter` until the enter
//! family brief fills this file (the lowering lowers none yet, so no card
//! reaches it), and [`Rows`] stays empty.

use crate::filter::{Refusal, Subtypes};
use gx_ir::enter::Entry;

/// A face's entry rows; empty until the enter family fills them.
#[derive(Clone, Debug, Default)]
pub struct Rows {}

/// Compiles the entry `e` into `rows`; refused `engine:enter` for now.
pub fn row(e: &Entry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let _ = (e, st, rows);
    Err("engine:enter".into())
}
