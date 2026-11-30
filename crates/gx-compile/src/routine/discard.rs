//! `gx-compile::routine::discard`: discarding cards (CR 701.9) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Cards { players, count }` | `DISCARD seat, n, #0`, once for one seat, or in a `FOR_EACH_SEAT` loop (no batch around it) | 701.9a, 701.9b |
//!
//! The op poses the discarding player's choice of exactly the number of cards
//! (the smaller of `n` and the hand), or discards the whole hand with no choice
//! when `n` reaches every card; the chosen cards are then discarded as one
//! batch (CR 701.9b, 101.3). A loop over seats must not sit in a batch, because
//! the choice suspends the routine (D4): each seat chooses and discards in
//! turn. A discard in a mana ability refuses `engine:discard in a mana ability`
//! (a mana ability resolves in its activation, where no choice is posed).

use super::{Compiled, Text, amount, each_seat};
use crate::filter::Refusal;
use gx_ir::discard::Discard;

/// Compiles a discard instruction `x` into `t`.
pub(super) fn line(x: &Discard, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Discard::Cards {
        players,
        count,
        random,
    } = x;
    if *random {
        return Err("engine:discard random".into());
    }
    if !c.adds.is_empty() {
        return Err("engine:discard in a mana ability".into());
    }
    let n = amount(count, c, t)?;
    each_seat(players, true, t, |s| format!("DISCARD {s}, {n}, #0"))
}
