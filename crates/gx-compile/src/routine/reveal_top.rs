//! `gx-compile::routine::reveal_top`: reveal the top card of a library (CR 701.20a,
//! 701.20b, 608.2c, 608.2h) as routine ops.
//!
//! `Library::RevealTop { player, n }` effect `i`: `TAKE_TOP sN, seat, #n` (the top
//! cards, still in the library), a `REVEAL` of each to every seat, a `GET` of each
//! property a later `Sum(p, Moved(i))` reads, and the set recorded for the readers.
//! The set is no mill's: a count or a move conjoins the graveyard only for a milled
//! set, so a revealed card is tested where it is and moved from there. An empty
//! library leaves an empty set. A reveal in a mana ability, in a batch or with no
//! set register to spare refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::library::look::{ALL, each_in};
use super::{Compiled, Text, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::filter::PlayerRef;

/// Compiles `Library::RevealTop { player, n }`.
pub(super) fn line(
    who: &PlayerRef,
    n: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched {
        return Err(sacrifice::THIS_WAY.into());
    }
    if !c.adds.is_empty() {
        return Err("engine:look in a mana ability".into());
    }
    if n == 0 {
        return Ok(());
    }
    c.library = true;
    let reg = sacrifice::free_set(t, "reveal")?;
    let seat = player(who, t)?;
    take(reg, &seat, n, t)?;
    let r = t.reg()?;
    each_in(reg, r, &format!("REVEAL {{o}}, #{ALL}"), t);
    sacrifice::capture(reg, n > 1, t)?;
    sacrifice::record_this_way_reg(t, reg);
    Ok(())
}

/// The `TAKE_TOP` of the top `n` cards of `seat`'s library into set register `reg`.
fn take(reg: u8, seat: &str, n: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    if crate::toggle::on("reveal-top-of-the-controller")
        || crate::toggle::on("reveal-top-reads-the-next-card")
    {
        return mutant(reg, seat, n, t);
    }
    t.lines.push(format!("TAKE_TOP s{reg}, {seat}, #{n}"));
    Ok(())
}

/// [`take`] with the test-only wrong compiles (scenario mutants).
#[cold]
#[inline(never)]
fn mutant(reg: u8, seat: &str, n: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Wrong compile (CR 701.20a, 400.3): the controller's library, not the named player's.
    let seat = if crate::toggle::on("reveal-top-of-the-controller") {
        "ctx.controller"
    } else {
        seat
    };
    // Wrong compile (CR 701.20a): the second card from the top, not the top.
    if crate::toggle::on("reveal-top-reads-the-next-card") {
        let k = t.reg()?;
        t.lines.push(format!("LOAD r{k}, #256"));
        t.lines.push(format!("MUL r{k}, r{k}, #256"));
        t.lines
            .push(format!("ADD r{k}, r{k}, #{}", u16::from(n) + 1));
        t.lines.push(format!("TAKE_TOP s{reg}, {seat}, r{k}"));
        return Ok(());
    }
    t.lines.push(format!("TAKE_TOP s{reg}, {seat}, #{n}"));
    Ok(())
}
