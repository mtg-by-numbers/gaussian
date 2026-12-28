//! `gx-compile::replace::drawn`: the row of a draw that becomes no draw, more
//! draws, more draws with a loss of life, or a win (CR 104.2b, 121.6, 614.11),
//! using `gx_prog::repl::drawn`.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ProgFilters, ReplDef, class, filter, flags, kind, less, qual, routine};
use crate::filter::Refusal;
use gx_ir::ability::{DrawnInstead, Repl};
use gx_ir::effect::Body;
use gx_ir::filter::PlayerSet;
use gx_ir::shield::BodyAct;
pub use gx_prog::repl::drawn::{AND_LOSE, WIN};

/// The most cards one replaced draw may become.
pub const MOST: u8 = 7;

/// The routine that makes `instead` of one draw.
fn routine(instead: &DrawnInstead) -> Result<u16, Refusal> {
    let refused = || Refusal::from("engine:replaced draw count");
    Ok(match *instead {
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
    })
}

/// What `r`, or the replacement that it holds under a condition, has a player do in place of a draw or after
/// damage, when that is a routine of its own (CR 614.11, 615.5).
pub(crate) fn run(r: &Repl) -> Option<&Body> {
    match r {
        Repl::When { repl, .. } => run(repl),
        Repl::DrawInstead {
            instead: DrawnInstead::Run(b),
            ..
        } => Some(b),
        Repl::DamageBody(x) => x.steps.iter().find_map(|s| match &s.act {
            BodyAct::Run(b) => Some(&**b),
            _ => None,
        }),
        _ => None,
    }
}

/// The row that has `instead` in place of each draw of `players`; `later`, of none that is the
/// first of its player's own draw step; `optional`, when the player chooses so. `out` is the face's rows so far.
pub(super) fn def(
    players: &PlayerSet,
    (later, optional): (bool, bool),
    instead: &DrawnInstead,
    out: &[ReplDef],
    pf: &mut ProgFilters<'_>,
) -> Result<ReplDef, Refusal> {
    let routine = match instead {
        DrawnInstead::Step(s) => super::body::number(false, core::slice::from_ref(s), out, pf)?,
        DrawnInstead::Run(_) => {
            let k = pf.run.take().ok_or("engine:replaced draw routine")?;
            super::body::run(k, pf)?
        }
        _ => routine(instead)?,
    };
    // Wrong compile (scenario mutant `LaterDrawIsAnyDraw`): the first one is replaced too.
    let later = later && !crate::toggle::on("later-draw-is-any-draw");
    // Wrong compile (scenario mutant `DrawMayIsMust`): nobody is asked.
    let optional = optional && !crate::toggle::on("draw-may-is-must");
    Ok(ReplDef {
        kind: kind::DRAW,
        zq: 0,
        qualifier: if later { qual::LATER_DRAW } else { qual::ANY },
        class: class::OTHER,
        flags: if optional { flags::OPTIONAL } else { 0 },
        routine,
        affected: less::seats(players)?,
        source: filter::ANY,
    })
}
