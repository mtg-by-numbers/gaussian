//! `gx-compile::replace::drawn`: the row of a draw that becomes no draw, more
//! draws, more draws with a loss of life, or a win (CR 104.2b, 121.6, 614.11),
//! using `gx_prog::repl::drawn`.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{ProgFilters, ReplDef, Subtypes, class, filter, flags, kind, less, qual, routine};
use crate::filter::Refusal;
use crate::layout::granted::Granted;
use gx_ir::ability::{DrawnInstead, Repl, Replaced};
use gx_ir::effect::Body;
use gx_ir::shield::{BodyAct, BodyStep};
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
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
        }
        | Repl::TextInstead(_, b) => Some(b),
        Repl::DamageBody(x) => followed(&x.steps),
        Repl::MovedThen { then, .. } => followed(then),
        _ => None,
    }
}

/// The text among `steps`.
fn followed(steps: &[BodyStep]) -> Option<&Body> {
    steps.iter().find_map(|s| match &s.act {
        BodyAct::Run(b) => Some(&**b),
        _ => None,
    })
}

/// The row of the routine of `r` ([`run`]), `None` when it has none of its own.
pub(crate) fn routine_row(
    r: &Repl,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Option<Result<u8, Refusal>> {
    let body = run(r)?;
    let mut row = || crate::routine::reflexive::row(body, None, st, granted);
    Some(match r {
        Repl::TextInstead(
            Replaced::Destroyed(_) | Replaced::Explores(_) | Replaced::Connives(_),
            _,
        )
        | Repl::MovedThen { .. } => crate::routine::reflexive::in_place(row),
        _ => row(),
    })
}

/// Whether the text of the row `t` does something to the permanent it belongs to, or keeps something with it
/// (CR 607.2a), so that two such permanents are not one effect twice (CR 616.1). Its controller and the
/// object that the replaced event is about are read through it and are no state of its own.
pub(crate) fn spends_its_own(t: &crate::layout::TriggerRow) -> bool {
    use gx_prog::filter::prop::{CONTROLLER, EVENT_OTHER};
    let plain = |i: &Instr| {
        let of = |p| i.args[2] == Arg::Imm(u16::from(p));
        i.op == Opcode::Get && (of(CONTROLLER) || of(EVENT_OTHER))
    };
    let ops = t.ops.iter().filter_map(|&op| Instr::decode(op).ok());
    ops.filter(|i| !plain(i))
        .any(|i| i.op == Opcode::Link || i.args.contains(&Arg::Ctx(Ctx::Source)))
}

/// The row that has a routine of its own in place of `of` (CR 614.6); a concession is no loss that is replaced
/// (CR 104.3a).
fn text(of: &Replaced, pf: &mut ProgFilters<'_>) -> Result<ReplDef, Refusal> {
    let k = pf.run.take().ok_or("engine:routine in place of an event")?;
    let (kind, zq, qualifier, affected) = match of {
        Replaced::YourLoss => (kind::SEAT_LEAVES, 0, qual::LOST, filter::YOU),
        Replaced::Destroyed(f) => (kind::ZONE_MOVE, super::DIE, qual::DESTROYED, pf.code(f)?),
        Replaced::YourScry => (kind::ACT, 0, qual::SCRIES, filter::YOU),
        Replaced::Draws(p, _) => (kind::ACT, 0, qual::DRAWS, less::seats(p)?),
        Replaced::Explores(f) => (kind::ACT, 0, qual::EXPLORES, pf.code(f)?),
        Replaced::Connives(f) => (kind::ACT, 0, qual::CONNIVES, pf.code(f)?),
    };
    let routine = super::body::run(k, pf)?;
    // Wrong compile (scenario mutant `DrawOfOneIsOfSeveral`): one card is as good as two.
    if let Replaced::Draws(_, least @ 2..) = of
        && !crate::toggle::on("draw-of-one-is-of-several")
        && let Some(body) = pf.bodies.as_mut().and_then(|b| b.last_mut())
    {
        (body.when, body.than) = (gx_prog::repl::body::when::AT_LEAST, *least);
    }
    Ok(ReplDef {
        kind,
        zq,
        qualifier,
        class: class::OTHER,
        flags: 0,
        routine,
        affected,
        source: filter::ANY,
    })
}

/// The row of `r`: a text in place of an event ([`text`]), or one that has `instead` in place of each draw of
/// `players`; `later`, of none that is the
/// first of its player's own draw step; `optional`, when the player chooses so. `out` is the face's rows so far.
pub(super) fn def(r: &Repl, out: &[ReplDef], pf: &mut ProgFilters<'_>) -> Result<ReplDef, Refusal> {
    let (players, later, optional, instead) = match r {
        Repl::DrawInstead {
            players,
            later,
            instead,
            optional,
        } => (players, *later, *optional, instead),
        Repl::TextInstead(of, _) => return text(of, pf),
        _ => return Err("engine:replaced draw".into()),
    };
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
