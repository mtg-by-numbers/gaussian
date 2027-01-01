//! `gx-compile::routine::players::votes`: every vote of one player of a loop over the voters, one after
//! another (CR 701.38a, 701.38d).
//!
//! | Line | Does |
//! |---|---|
//! | `LOAD rN, #0` | the votes cast |
//! | the body; `ADD rN, rN, #1` | one vote |
//! | `COUNT_SET rD, set`; `JUMP_IF_NOT rD, #end` | in a vote for objects: there was nothing to vote for |
//! | `GET rD, seat, #MORE_VOTES`; `LE rD, rN, rD`; `JUMP_IF_NOT rD, #end` | none is left |
//! | `GET rD, seat, #MORE_VOTES + 1 << 8`; `LE rD, rN, rD`; `JUMP_IF rD` to the body | the next one has to be cast |
//! | `CHOOSE_MAY rD, seat`; `JUMP_IF rD` to the body | or the player says whether to cast it |
//!
//! What a player has beyond the first vote is read after each vote: a permanent that gives one may have left
//! with its owner while the player was asked (CR 800.4a). The votes that a player may cast come last, so
//! whoever declines one has cast every vote that they had to.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::super::{Compiled, Text, flow};
use crate::filter::Refusal;
use crate::toggle::on;
use gx_prog::filter::prop::MORE_VOTES;

/// The body `vote` for the player in register `s`, once and again for each further vote. `picks` is the set
/// register that holds what the vote was for, empty when there was nothing to vote for.
pub(in crate::routine) fn each(
    (s, picks): (u8, Option<u8>),
    c: &mut Compiled,
    t: &mut Text<'_>,
    vote: impl FnOnce(&mut Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let cast = t.reg()?;
    // Wrong compile (scenario mutant `CountStandsWhileAsked`): the votes are counted once, before the first.
    let again = !on("further-votes-read-once");
    let count = |r: u8| format!("GET r{r}, r{s}, #{MORE_VOTES}");
    let before = if again { None } else { Some(t.reg()?) };
    if let Some(all) = before {
        t.lines.push(count(all));
    }
    t.lines.push(format!("LOAD r{cast}, #0"));
    let head = t.pc();
    vote(c, t)?;
    t.lines.push(format!("ADD r{cast}, r{cast}, #1"));
    let d = t.reg()?;
    // Wrong compile (scenario mutant `NothingAskedAgain`): a player with nothing to vote for is asked again.
    let picks = picks.filter(|_| !on("vote-again-for-nothing"));
    let nothing = picks.map(|set| {
        t.lines.push(format!("COUNT_SET r{d}, s{set}, #0"));
        flow::hole(t)
    });
    if before.is_none() {
        t.lines.push(count(d));
    }
    t.lines
        .push(format!("LE r{d}, r{cast}, r{}", before.unwrap_or(d)));
    let none = flow::hole(t);
    let must = u16::from(MORE_VOTES) | 1 << 8;
    t.lines.push(format!("GET r{d}, r{s}, #{must}"));
    t.lines.push(format!("LE r{d}, r{cast}, r{d}"));
    t.lines.push(format!("JUMP_IF r{d}, #{head}"));
    t.lines.push(format!("CHOOSE_MAY r{d}, r{s}"));
    t.lines.push(format!("JUMP_IF r{d}, #{head}"));
    let end = t.pc();
    for hole in nothing.into_iter().chain([none]) {
        flow::fill(t, hole, format!("JUMP_IF_NOT r{d}, #{end}"));
    }
    t.release(mark, c);
    Ok(())
}
