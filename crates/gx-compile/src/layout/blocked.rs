//! `gx-compile::layout::blocked`: "whenever [a creature] becomes blocked"
//! (`TriggerEvent::BecomesBlocked`; CR 509.3c).
//!
//! The row is the declaration-of-blockers row (`On::BlockersDeclared`): one
//! `Act` per attacking creature once every blocker is declared, its count of
//! blockers in the event's `c` (`gx-core::control::combat::block::send`). A
//! trigger-time [`cond::EVENT_N`] of at least one keeps the attackers nothing
//! blocked out, so the row fires once per combat for a blocked attacker,
//! however many creatures block it. The condition is tested when the event
//! occurs only (CR 603.2); the routine holds no copy of it.
//!
//! Refused: an intervening "if" or a turn limit beside it (the row has one
//! condition).

use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{Filter, ObjRef};
use gx_prog::filter::{self as pf, cmp};
use gx_prog::spell::{Cond, cond, seat};

use crate::filter::{self, Refusal, Site, Subtypes};

/// The row's condition and extra `this` bits: for a `BecomesBlocked` event
/// the blocker count of at least one (`got`, from the earlier steps, must be
/// empty), else `got` unchanged.
pub(super) fn cond(ev: &TriggerEvent, got: (Cond, u8)) -> Result<(Cond, u8), Refusal> {
    if !matches!(ev, TriggerEvent::BecomesBlocked(_)) {
        return Ok(got);
    }
    if got.0.kind != cond::NONE || got.1 != 0 {
        return Err("engine:becomes blocked with a condition".into());
    }
    if crate::toggle::on("becomes-blocked-every-attacker") {
        return Ok(got);
    }
    Ok((
        Cond {
            kind: cond::EVENT_N,
            filter: pf::Filter::ANY,
            cmp: cmp::GE,
            value: 1,
        },
        0,
    ))
}

/// `ev` without a [`TriggerEvent::PairOther`] layer: the pair event and the
/// filter its other creature must pass, for damage tested at both ends the recipient's.
pub(super) fn peel(ev: &TriggerEvent) -> (&TriggerEvent, Option<&Filter>) {
    match ev {
        TriggerEvent::PairOther(inner, other) => (inner.as_ref(), Some(other)),
        TriggerEvent::Damage(x) => (ev, crate::dmgtrig::recipient_beside(x)),
        _ => (ev, None),
    }
}

/// The seat bits of a row on `ev`: "whenever [a creature] blocks" is heard once per combat for the
/// creature (CR 509.3a), "blocks a creature" once for each creature it blocks (CR 509.3b).
pub(super) fn once(ev: &TriggerEvent, other: Option<&Filter>, bits: u8) -> u8 {
    if matches!(ev, TriggerEvent::Blocks(_)) && other.is_none() {
        bits | seat::FIRST
    } else {
        bits
    }
}

/// The row's condition of [`cond`] and [`pair_cond`] with its `this` bits, and its `members`: a test of the damage
/// against a toughness is asked beside that of the pair's other object (CR 120.3, 603.2).
pub(super) fn pair_row(
    ev: &TriggerEvent,
    other: Option<&Filter>,
    (members, got): ([Cond; 2], (Cond, u8)),
    st: &Subtypes,
) -> Result<((Cond, u8), [Cond; 2]), Refusal> {
    let got = cond(ev, got)?;
    if other.is_some() && got.0.kind == cond::DAMAGE_VS_TOUGHNESS {
        let (pair, marks) = pair_cond(ev, other, (Cond::NONE, got.1), st)?;
        let (row, members) = super::nth::both(pair, got.0)?;
        return Ok(((row, marks), members));
    }
    Ok((pair_cond(ev, other, got, st)?, members))
}

/// The row's condition for the other creature of a block pair (CR 509.3d,
/// 603.2): the test of the creature the row's own filter does not read, made
/// as the event occurs. `got`, from the earlier steps, must be empty.
fn pair_cond(
    ev: &TriggerEvent,
    other: Option<&Filter>,
    got: (Cond, u8),
    st: &Subtypes,
) -> Result<(Cond, u8), Refusal> {
    let Some(other) = other else {
        return Ok(got);
    };
    if got.0.kind != cond::NONE || got.1 != 0 {
        return Err("engine:block pair other with a condition".into());
    }
    // CR 702.110b: the creature sacrificed to an exploit.
    if matches!(ev, TriggerEvent::Exploits(_)) {
        return Ok((
            Cond {
                kind: cond::EXPLOITED_OTHER,
                filter: filter::compile(other, Site::Other, st)?,
                cmp: cmp::EQ,
                value: 0,
            },
            0,
        ));
    }
    // CR 115.9c, 603.2: "deals damage to that creature", the one the spell targets.
    let sole = Filter::SameObject(ObjRef::EventSpellSoleTarget);
    if matches!(ev, TriggerEvent::Damage(x) if crate::dmgtrig::recipient_beside(x) == Some(&sole)) {
        let row = Cond {
            kind: cond::BLOCK_PAIR_OTHER,
            filter: pf::Filter::ANY,
            cmp: cmp::EQ,
            value: cond::PAIR_DAMAGE_SOLE_TARGET,
        };
        return Ok((row, 0));
    }
    // The blocked creature's row reads the blocker as the other one, and a row
    // about the object dealt damage reads the source of that damage (CR 120.3); a row
    // about the source reads the recipient, and has no room for a third test.
    let value = match ev {
        TriggerEvent::Damage(x) if crate::dmgtrig::recipient_beside(x) == Some(other) => {
            cond::PAIR_DAMAGE_RECIPIENT
        }
        TriggerEvent::Damage(x) if crate::dmgtrig::recipient_beside(x).is_some() => {
            return Err("engine:damage object tests".into());
        }
        TriggerEvent::Damage(_) => cond::PAIR_DAMAGE_SOURCE,
        TriggerEvent::BecomesBlockedBy(_) => 1,
        _ => 0,
    };
    Ok((
        Cond {
            kind: cond::BLOCK_PAIR_OTHER,
            filter: filter::compile(other, Site::Other, st)?,
            cmp: cmp::EQ,
            value,
        },
        0,
    ))
}
