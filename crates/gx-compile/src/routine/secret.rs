//! `gx-compile::routine::secret`: what players choose secretly, and reading it (CR 101.4).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Secret::Number(p, lo, hi)` | `LOAD rD, #number_range(lo, hi)`, `CHOOSE_VALUE rD, #CHOICE_NUMBER, p`, `HIDE_ANSWER rD, p` | 101.4, 107.1, 608.2d |
//! | `Secret::Word { by, of, words, open }` | the same with the numbers 1 to `words`, asked of `by` and kept for `of`; an open one is shown at once by `REVEAL_ANSWERS #0` | 608.2d, 701.38b |
//! | `Secret::Player(p, set)` | `CHOOSE_SEAT` among the set ([`pick_player::question`]), `HIDE_ANSWER rD, p`: the answer is the seat's bit | 701.38b |
//! | `Secret::Reveal` | `REVEAL_ANSWERS #0` | 101.4 |
//! | `Expr::Secret(a)` | `GET rD, p or ctx.controller, #SECRET` with what is asked in the high byte | 608.2h |
//! | the end of a routine that hid one | `REVEAL_ANSWERS #1` | |
//!
//! `HIDE_ANSWER` is always the op right after the question ([`check`]), and nothing reads an answer before the reveal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, pick_player};
use crate::filter::Refusal;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::secret::{Answer, Secret};
use gx_prog::filter::{prop, secret as mode};

const HIDE: &str = "HIDE_ANSWER ";

fn shows() -> String {
    format!("REVEAL_ANSWERS #{}", mode::SHOW)
}

/// Asks `by` for a number from `lo` to `hi` and keeps the answer, hidden, as the one of `of`.
fn number(
    (by, of): (PlayerRef, PlayerRef),
    (lo, hi): (u8, u8),
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let range = gx_prog::op::number_range(lo, hi).ok_or("engine:range of a chosen number")?;
    let seat = super::player(&by, t)?;
    let whose = super::player(&of, t)?;
    let d = t.reg()?;
    t.lines.push(format!("LOAD r{d}, #{range}"));
    let imm = gx_prog::op::CHOICE_NUMBER;
    t.lines.push(format!("CHOOSE_VALUE r{d}, #{imm}, {seat}"));
    t.lines.push(format!("{HIDE}r{d}, {whose}"));
    Ok(())
}

/// Emits one step (module docs).
pub(super) fn line(x: Secret, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if x.by().is_some() && (t.batched || t.lines.contains(&shows())) {
        return Err("engine:secret choice after a reveal".into());
    }
    match x {
        Secret::Number(who, lo, hi) => number((who, who), (lo, hi), t)?,
        Secret::Word {
            by,
            of,
            words,
            open,
        } => {
            number((by, of), (1, words), t)?;
            if open {
                t.lines.push(shows());
            }
        }
        Secret::Player(who, among) => {
            let seat = super::player(&who, t)?;
            // Wrong compile (scenario mutant): "another player" is any player.
            let among = if crate::toggle::on("secret-vote-may-be-for-oneself") {
                PlayerSet::All
            } else {
                among
            };
            let mask = pick_player::question(&who, (&among, None), None, c, t)?.mask;
            t.lines.push(format!("{HIDE}r{mask}, {seat}"));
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
        Answer::Times(word) => {
            // Wrong compile (scenario mutant): every number of votes is the first word's.
            let word = if crate::toggle::on("secret-votes-are-the-first-words") {
                1
            } else {
                word
            };
            let d = t.reg()?;
            t.lines.push(format!("LOAD r{d}, #{word}"));
            (format!("r{d}"), mode::HOW_MANY)
        }
        Answer::ForPlayer(p) => {
            // Wrong compile (scenario mutant): the votes each player got are read as yours.
            let p = if crate::toggle::on("secret-votes-for-a-player-are-yours") {
                PlayerRef::You
            } else {
                p
            };
            let (p, d) = (super::player(&p, t)?, t.reg()?);
            t.lines.push(format!("GET r{d}, {p}, #{}", prop::SEAT_BIT));
            (format!("r{d}"), mode::HOW_MANY)
        }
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
