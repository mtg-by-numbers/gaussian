//! `gx-compile::routine::keyword_act::attraction`: opening an Attraction and rolling to visit them.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `KeywordAct::OpenAttraction(p)` | `OPEN_ATTRACTION rA, p`; `PUT_ONTO_BATTLEFIELD rA, p, #0`; `DESIGNATE rA, #DESIGNATE_ACT, #OPENED` | 701.51b, 701.51c |
//! | `KeywordAct::RollToVisit(p)` | `ROLL rN, #6, p`, its record, then `DESIGNATE p, #DESIGNATE_ACT, ROLLED_TO_VISIT` with `rN` | 701.52a |
//!
//! With no card on the deck `rA` is dead and the two ops after it do nothing. The engine finds what a roll visits
//! (`gx-core::exec::attraction`).

use crate::filter::Refusal;
use crate::routine::{Text, acts, dice, player};
use gx_ir::filter::PlayerRef;
use gx_prog::enter::acts::{OPENED, ROLLED_TO_VISIT};

/// `KeywordAct::OpenAttraction`.
pub(super) fn open(p: &PlayerRef, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:open an Attraction in a batch".into());
    }
    let who = player(p, t)?;
    let mark = t.next;
    let a = t.reg()?;
    t.lines.push(format!("OPEN_ATTRACTION r{a}, {who}"));
    t.lines
        .push(format!("PUT_ONTO_BATTLEFIELD r{a}, {who}, #0"));
    acts::did(&format!("r{a}"), OPENED, t);
    t.next = mark;
    Ok(())
}

/// `KeywordAct::RollToVisit`.
pub(super) fn roll(p: &PlayerRef, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:roll to visit in a batch".into());
    }
    let who = player(p, t)?;
    let mark = t.next;
    let n = t.reg()?;
    t.lines.push(format!("ROLL r{n}, #6, {who}"));
    dice::heard(&who, n, t)?;
    acts::did_with(&who, ROLLED_TO_VISIT, &format!("r{n}"), t)?;
    t.next = mark;
    Ok(())
}
