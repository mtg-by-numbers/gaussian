//! `gx-compile::replace::drawn`: the row of a draw that becomes no draw, more
//! draws, more draws with a loss of life, or a win (CR 104.2b, 121.6, 614.11).
//!
//! The arguments are those of `gx_view::repl_index::drawn`; `gx-core`'s table test
//! compares them.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ReplDef, class, filter, kind, less, qual, routine};
use crate::filter::Refusal;
use gx_ir::ability::DrawnInstead;
use gx_ir::filter::PlayerSet;

/// The argument of a `GAIN_INSTEAD` on a draw whose player wins the game.
pub const WIN: u16 = 0xFFE;
/// The bit of a `GAIN_INSTEAD` on a draw whose player draws cards and loses life:
/// the number of cards from bit 4, the life below it.
pub const AND_LOSE: u16 = 0x800;
/// The most cards one replaced draw may become.
pub const MOST: u8 = 7;

/// The row that replaces each draw of `players` with `instead`.
pub(super) fn def(players: &PlayerSet, instead: DrawnInstead) -> Result<ReplDef, Refusal> {
    let refused = || Refusal::from("engine:replaced draw count");
    let routine = match instead {
        DrawnInstead::Nothing => routine::code(routine::DROP, 0),
        // Wrong compile (scenario mutant `DrawInsteadOfWin`): the win is a draw.
        DrawnInstead::Win if crate::toggle::on("draw-instead-of-win") => {
            routine::code(routine::REPEAT, 1)
        }
        DrawnInstead::Win => routine::code(routine::GAIN_INSTEAD, WIN),
        DrawnInstead::Draw(n) if (1..=MOST).contains(&n) => {
            routine::code(routine::REPEAT, u16::from(n))
        }
        DrawnInstead::DrawAndLose(n, m) if (1..=MOST).contains(&n) && (1..16).contains(&m) => {
            // Wrong compile (scenario mutant `DrawForgetsLoss`): no life is lost.
            if crate::toggle::on("draw-forgets-loss") {
                routine::code(routine::REPEAT, u16::from(n))
            } else {
                let arg = AND_LOSE | u16::from(n) << 4 | u16::from(m);
                routine::code(routine::GAIN_INSTEAD, arg)
            }
        }
        _ => return Err(refused()),
    };
    Ok(ReplDef {
        kind: kind::DRAW,
        zq: 0,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: 0,
        routine,
        affected: less::seats(players)?,
        source: filter::ANY,
    })
}
