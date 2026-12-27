//! `gx-compile::replace::less`: the rows of a gain of life that becomes none or
//! a loss (CR 119.3, 614.1a), using `gx_prog::repl::less`.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ReplDef, class, filter, kind, qual, routine};
use crate::filter::Refusal;
use gx_ir::filter::{PlayerRef, PlayerSet};
pub use gx_prog::repl::less::{LESS, LOSE_THAT_MUCH};

/// The row of a gain of life by `players` that becomes no gain, or a loss of that
/// much when `lose` is set.
pub(super) fn gain_def(players: &PlayerSet, lose: bool) -> Result<ReplDef, Refusal> {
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
pub(super) fn lose_def(players: &PlayerSet, factor: u8) -> Result<ReplDef, Refusal> {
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

/// The affected filter of an event that happens to `players`.
pub(super) fn seats(players: &PlayerSet) -> Result<u16, Refusal> {
    Ok(match players {
        PlayerSet::All => filter::ANY,
        PlayerSet::Opponents(PlayerRef::You) => filter::OPPONENT,
        PlayerSet::One(PlayerRef::You) => filter::YOU,
        _ => return Err("engine:replaced player event players".into()),
    })
}
