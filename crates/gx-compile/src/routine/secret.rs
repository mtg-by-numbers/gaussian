//! `gx-compile::routine::secret`: what players choose secretly, and reading it (CR 101.4).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Secret::Number(p, lo, hi)` | `LOAD rD, #number_range(lo, hi)`, `CHOOSE_VALUE rD, #CHOICE_NUMBER, p`, `HIDE_ANSWER rD, p` | 101.4, 107.1, 608.2d |
//! | `Secret::Reveal` | `REVEAL_ANSWERS #0` | 101.4 |
//! | `Expr::Secret(a)` | `GET rD, p or ctx.controller, #SECRET` with what is asked in the high byte | 608.2h |
//! | the end of a routine that hid one | `REVEAL_ANSWERS #1` | |
//!
//! `HIDE_ANSWER` is always the op right after the question ([`check`]), and nothing reads an answer before the reveal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Text;
use crate::filter::Refusal;
use gx_ir::secret::{Answer, Secret};
use gx_prog::filter::{prop, secret as mode};

const HIDE: &str = "HIDE_ANSWER ";

fn shows() -> String {
    format!("REVEAL_ANSWERS #{}", mode::SHOW)
}

/// Emits one step (module docs).
pub(super) fn line(x: Secret, t: &mut Text<'_>) -> Result<(), Refusal> {
    match x {
        Secret::Number(who, lo, hi) => {
            if t.batched || t.lines.contains(&shows()) {
                return Err("engine:secret choice after a reveal".into());
            }
            let range =
                gx_prog::op::number_range(lo, hi).ok_or("engine:range of a chosen number")?;
            let seat = super::player(&who, t)?;
            let d = t.reg()?;
            t.lines.push(format!("LOAD r{d}, #{range}"));
            let imm = gx_prog::op::CHOICE_NUMBER;
            t.lines.push(format!("CHOOSE_VALUE r{d}, #{imm}, {seat}"));
            t.lines.push(format!("{HIDE}r{d}, {seat}"));
        }
        Secret::Reveal => {
            if !t.lines.iter().any(|l| l.starts_with(HIDE)) {
                return Err("engine:reveal of no secret choice".into());
            }
            t.lines.push(shows());
        }
    }
    Ok(())
}

/// The operand that holds `a`.
pub(super) fn read(a: Answer, t: &mut Text<'_>) -> Result<String, Refusal> {
    if !t.lines.contains(&shows()) {
        return Err("engine:secret choice read before its reveal".into());
    }
    let (seat, how) = match a {
        Answer::Of(p) => (super::player(&p, t)?, mode::OF_SEAT),
        // Wrong compile (scenario mutant): the lowest number for the highest.
        Answer::Highest if crate::toggle::on("secret-highest-is-the-lowest") => {
            ("ctx.controller".into(), mode::LEAST)
        }
        Answer::Highest => ("ctx.controller".into(), mode::MOST),
        Answer::Lowest => ("ctx.controller".into(), mode::LEAST),
    };
    let code = u16::from(prop::SECRET) | u16::from(how) << 8;
    let d = t.reg()?;
    t.lines.push(format!("GET r{d}, {seat}, #{code}"));
    Ok(format!("r{d}"))
}

/// Frees the rows of a routine that hid an answer, as its last op but `RET`.
pub(super) fn close(t: &mut Text<'_>) {
    if t.lines.iter().any(|l| l.starts_with(HIDE)) {
        t.lines.push(format!("REVEAL_ANSWERS #{}", mode::FORGET));
    }
}
