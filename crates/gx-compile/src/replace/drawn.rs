//! `gx-compile::replace::drawn`: the row of a draw that becomes no draw, more
//! draws, more draws with a loss of life, or a win (CR 104.2b, 121.6, 614.11),
//! using `gx_prog::repl::drawn`.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ReplDef, class, filter, kind, less, qual, routine};
use crate::filter::Refusal;
use gx_ir::ability::DrawnInstead;
use gx_ir::filter::PlayerSet;
pub use gx_prog::repl::drawn::{AND_LOSE, WIN};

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
