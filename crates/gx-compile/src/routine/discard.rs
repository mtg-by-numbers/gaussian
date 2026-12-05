//! `gx-compile::routine::discard`: discarding cards (CR 701.9) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `AnyNumber` | `routine::m1p_choose` | 701.9b, 608.2d |
//! | `Cards { players, count }` | `DISCARD seat, n, #0` for one seat; `DISCARD ctx.controller, n, #1` for each player, `#2` for each opponent: one APNAP choice, then one batch | 701.9a, 701.9b, 101.4 |
//!
//! The op poses the discarding player's choice of exactly the number of cards
//! (the smaller of `n` and the hand), or discards the whole hand with no choice
//! when `n` reaches every card; the chosen cards are then discarded as one
//! batch (CR 701.9b, 101.3). Each player or opponent is one op, not a loop:
//! every seat chooses in APNAP order, then all discard together (CR 101.4). A
//! choice suspends the routine, so the op never sits in a batch (D4). A discard in a mana ability refuses `engine:discard in a mana ability`
//! (a mana ability resolves in its activation, where no choice is posed).

use super::{Compiled, Text, amount, each_seat};
use crate::filter::Refusal;
use gx_ir::discard::Discard;
use gx_ir::filter::{PlayerRef, PlayerSet};

/// Compiles a discard instruction `x` into `t`.
pub(super) fn line(x: &Discard, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Discard::Cards {
        players,
        count,
        random,
    } = x
    else {
        // CR 608.2d: any number, the M1P-19 lane's.
        return super::m1p::choose::discard_any(c, t);
    };
    if *random {
        return Err("engine:discard random".into());
    }
    if !c.adds.is_empty() {
        return Err("engine:discard in a mana ability".into());
    }
    let n = amount(count, c, t)?;
    // CR 101.4: every seat chooses in APNAP order, then all discard at once:
    // one op with a flag, not a loop that discards seat by seat.
    let flag = match players {
        PlayerSet::All => 1,
        PlayerSet::Opponents(PlayerRef::You) => 2,
        PlayerSet::Opponents(_) => return Err("engine:opponents of another player".into()),
        PlayerSet::One(_) => {
            return each_seat(players, true, t, |s| format!("DISCARD {s}, {n}, #0"));
        }
    };
    t.lines
        .push(format!("DISCARD ctx.controller, {n}, #{flag}"));
    Ok(())
}
