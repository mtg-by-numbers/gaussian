//! `gx-compile::replace::less`: the rows of a gain of life that becomes none or
//! a loss (CR 119.3, 614.1a), using `gx_prog::repl::less`, and of another deed
//! of a player of which there is another number, or none.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ReplDef, class, filter, kind, qual, routine};
use crate::filter::Refusal;
use crate::routine::m1p::zonerepl::TO_GRAVEYARD;
use gx_ir::ability::{Another, Deed, Repl};
use gx_ir::filter::{PlayerRef, PlayerSet};
pub use gx_prog::repl::less::{LESS, LOSE_THAT_MUCH};

/// The row of `r`, one of this module's replacements.
pub(super) fn def(r: &Repl) -> Result<ReplDef, Refusal> {
    match r {
        Repl::GainLifeInstead { players, lose } => gain_def(players, *lose),
        Repl::LoseLifeTimes { players, factor } => lose_def(players, *factor),
        Repl::Deed { players, deed, to } => deed_def(players, *deed, *to),
        _ => unreachable!("less::def: not a replaced deed of a player"),
    }
}

/// The row of a gain of life by `players` that becomes no gain, or a loss of that
/// much when `lose` is set.
fn gain_def(players: &PlayerSet, lose: bool) -> Result<ReplDef, Refusal> {
    // Wrong compile (scenario mutant `GainBecomesNothing`): the loss is dropped.
    let lose = lose && !crate::toggle::on("gain-becomes-nothing");
    Ok(ReplDef {
        kind: kind::GAIN_LIFE,
        zq: 0,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: 0,
        routine: if lose {
            routine::code(routine::GAIN_INSTEAD, LOSE_THAT_MUCH)
        } else {
            routine::code(routine::DROP, 0)
        },
        affected: seats(players)?,
        source: filter::ANY,
    })
}

/// The row of a loss of life by `players` that becomes `factor` times as much.
fn lose_def(players: &PlayerSet, factor: u8) -> Result<ReplDef, Refusal> {
    Ok(ReplDef {
        kind: kind::LOSE_LIFE,
        zq: 0,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::MULTIPLY, u16::from(factor)),
        affected: seats(players)?,
        source: filter::ANY,
    })
}

/// The row of a deed of `players` of which there is another number, or none (CR 614.1a, 614.10).
fn deed_def(players: &PlayerSet, deed: Deed, to: Another) -> Result<ReplDef, Refusal> {
    let (kind, zq, qualifier) = match deed {
        Deed::GetEnergy => (kind::ADD_COUNTERS, 0, qual::ENERGY),
        Deed::Mill => (kind::ZONE_MOVE, TO_GRAVEYARD, qual::MILLED),
        Deed::ExtraTurn => (kind::TURN_BEGIN, 0, qual::EXTRA_TURN),
    };
    let (form, n) = match (to, deed) {
        (Another::Times(n), Deed::GetEnergy | Deed::Mill) => (routine::MULTIPLY, n),
        (Another::Plus(n), Deed::GetEnergy | Deed::Mill) => (routine::ADD, n),
        (Another::None, Deed::ExtraTurn) => (routine::DROP, 0),
        _ => return Err("engine:replaced player event amount".into()),
    };
    let n = u16::from(n);
    if n > gx_prog::repl::put_counters::MAX {
        return Err("engine:replaced player event amount".into());
    }
    Ok(ReplDef {
        kind,
        zq,
        qualifier,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(form, n),
        affected: seats(players)?,
        source: filter::ANY,
    })
}

/// The affected filter of an event that happens to `players`.
pub(super) fn seats(players: &PlayerSet) -> Result<u16, Refusal> {
    Ok(match players {
        PlayerSet::All => filter::ANY,
        PlayerSet::Opponents(PlayerRef::You) => filter::OPPONENT,
        PlayerSet::One(PlayerRef::You) => filter::YOU,
        // CR 303.4b: the player the source is attached to.
        PlayerSet::One(PlayerRef::EnchantedBy(gx_ir::filter::ObjRef::Source)) => {
            filter::PLAYER_ENCHANTED
        }
        _ => return Err("engine:replaced player event players".into()),
    })
}
