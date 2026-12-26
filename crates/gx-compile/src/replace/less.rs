//! `gx-compile::replace::less`: the routine arguments of a replacement that makes
//! less of an event, and the rows of a gain of life that becomes none or a loss
//! (CR 119.3, 614.1a).
//!
//! The arguments are those of `gx_view::repl_index::less`; the compiler does not
//! depend on that crate, so they are here too and `gx-core`'s table test compares
//! them.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ReplDef, class, filter, kind, qual, routine};
use crate::filter::Refusal;
use gx_ir::filter::{PlayerRef, PlayerSet};

/// Added to the number of a damage row's `ADD`, which then takes it away, or
/// `MULTIPLY`, which then divides by it.
pub const LESS: u16 = 0x100;
/// The argument of a `GAIN_INSTEAD` whose player loses the event's amount.
pub const LOSE_THAT_MUCH: u16 = 0xFFF;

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

/// The affected filter of an event that happens to `players`.
pub(super) fn seats(players: &PlayerSet) -> Result<u16, Refusal> {
    Ok(match players {
        PlayerSet::All => filter::ANY,
        PlayerSet::Opponents(PlayerRef::You) => filter::OPPONENT,
        PlayerSet::One(PlayerRef::You) => filter::YOU,
        _ => return Err("engine:replaced player event players".into()),
    })
}
