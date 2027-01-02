//! `gx-compile::routine::players::kept`: the set of players one loop of a body finds and a
//! later loop acts for (CR 608.2c, 608.2h), "each player who does draws seven cards".
//!
//! | IR | Ops |
//! |---|---|
//! | the loop with an `Effect::KeepPlayer` | `SUB rM, rM, rM` before it |
//! | `Effect::KeepPlayer(p)` | `GET rB, p, #SEAT_BIT`; `ADD rM, rM, rB` |
//! | the same outside a loop, for a player who is no target | `SUB rM, rM, rM` before it, when the set is not there yet |
//! | `Effect::KeepPlayer(Target(j))` for the places of a word of players, first in the body | [`word`] |
//! | `Cond::Kept(p)` | [`bit_of`]: 1 when the bit of `p` is in `rM` |
//!
//! `rM` holds one bit for each seat, the seat's own (`prop::SEAT_BIT`), since a player may
//! leave the game between the loops (CR 104.3a, 800.4a). A loop visits a seat once and adds
//! it once. A body has one such set.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::super::{Text, player, targets};
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::flow::Cond;
use gx_prog::filter::prop;

/// How many times the effect `e` of a loop's body adds to the set.
fn count(e: &Effect) -> usize {
    match e {
        Effect::KeepPlayer(_) => 1,
        Effect::If {
            then, otherwise, ..
        } => then.iter().chain(otherwise).map(count).sum(),
        Effect::MayBy(_, v) | Effect::May(v) => v.iter().map(count).sum(),
        _ => 0,
    }
}

/// Whether the effect `e` of a loop's body adds to the set.
fn adds(e: &Effect) -> bool {
    count(e) > 0
}

/// What `e` does for a player in the set, or not in it; `None` for any other effect.
pub(super) fn acts(e: &Effect) -> Option<&[Effect]> {
    match e {
        Effect::If {
            cond: Cond::Kept(_),
            then,
            ..
        } => Some(then),
        Effect::If {
            cond: Cond::Not(c),
            then,
            ..
        } if matches!(**c, Cond::Kept(_)) => Some(then),
        _ => None,
    }
}

/// Empties the set before the loop over `body`, when one of its effects fills it.
pub(super) fn open(body: &[Effect], t: &mut Text<'_>) -> Result<(), Refusal> {
    if !body.iter().any(adds) {
        return Ok(());
    }
    empty(t)
}

/// The body's one set of players, with nobody in it.
fn empty(t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.kept_players.is_some() || t.batched {
        return Err("engine:second set of players".into());
    }
    let m = t.reg()?;
    t.lines.push(format!("SUB r{m}, r{m}, r{m}"));
    t.kept_players = Some(m);
    Ok(())
}

/// The players of the word of targets the effects `list` keep first (CR 601.2c, 608.2b), and
/// how many effects that is. Each place's register turns into its seat's bit, 0 for a target
/// that was not chosen or is no longer legal (a dead register skips the jump), and the first
/// becomes `rM`; the others are free again, for no later effect may read a target.
pub(in crate::routine) fn word(list: &[Effect], t: &mut Text<'_>) -> Result<usize, Refusal> {
    let places: Vec<u8> = list
        .iter()
        .map_while(|e| match e {
            Effect::KeepPlayer(PlayerRef::Target(j)) => Some(*j),
            _ => None,
        })
        .collect();
    let [m, more @ ..] = &places[..] else {
        return Ok(0);
    };
    if targets::reads_any(list.get(places.len()..).unwrap_or(&[])) {
        return Err("engine:target beside a word of players".into());
    }
    for j in &places {
        t.lines.push(format!("GET r{j}, r{j}, #{}", prop::SEAT_BIT));
        let end = t.pc() + 2;
        t.lines.push(format!("JUMP_IF r{j}, #{end}"));
        t.lines.push(format!("LOAD r{j}, #0"));
    }
    for j in more {
        t.lines.push(format!("ADD r{m}, r{m}, r{j}"));
    }
    t.kept_players = Some(*m);
    t.next = m + 1;
    Ok(places.len())
}

/// `Effect::KeepPlayer(p)`: adds the bit of `p`, skipping departed seats (CR 800.4a) and
/// duplicates. For `DefendingPlayerOf(EventSubject)` in a batch attack trigger, adds each
/// distinct still-in-game defending player of the event group's attackers (CR 508.1b, 508.5).
pub(in crate::routine) fn add(
    p: &PlayerRef,
    c: &mut super::super::Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if matches!(
        p,
        PlayerRef::DefendingPlayerOf(gx_ir::filter::ObjRef::EventSubject)
    ) && t.trigger
    {
        if t.kept_players.is_none() {
            empty(t)?;
        }
        let m = t.kept_players.ok_or("engine:word of players in a mode")?;
        let mark = t.next;
        crate::routine::evmember::each(c, t, |_, t, o| {
            let seat = t.reg()?;
            t.lines
                .push(format!("GET r{seat}, {o}, #{}", prop::DEFENDING));
            add_seat(m, &format!("r{seat}"), t)
        })?;
        t.release(mark, c);
        return Ok(());
    }
    // One player kept by themselves, "each player other than that one": the set starts here.
    if t.kept_players.is_none() && !matches!(p, PlayerRef::Target(_)) {
        empty(t)?;
    }
    let m = t.kept_players.ok_or("engine:word of players in a mode")?;
    let s = player(p, t)?;
    add_seat(m, &s, t)
}

/// Adds `s`'s seat bit to mask `r{m}` if `s` is a live seat and not already in `r{m}`
/// (CR 800.4a: a departed seat's dead `SEAT_BIT` must not poison `r{m}`).
fn add_seat(m: u8, s: &str, t: &mut Text<'_>) -> Result<(), Refusal> {
    let b = t.reg()?;
    t.lines.push(format!("GET r{b}, {s}, #{}", prop::SEAT_BIT));
    // Wrong compile (scenario mutant, CR 800.4a): adds dead SEAT_BIT straight into rM.
    if crate::toggle::on("kept-dead-seat-poisons-mask") {
        t.lines.push(format!("ADD r{m}, r{m}, r{b}"));
        return Ok(());
    }
    let live = t.pc() + 2;
    t.lines.push(format!("JUMP_IF r{b}, #{live}"));
    let skip_dead = super::super::flow::hole(t);
    let (q, odd) = (t.reg()?, t.reg()?);
    t.lines.push(format!("DIV r{q}, r{m}, r{b}"));
    t.lines.push(format!("DIV r{odd}, r{q}, #2"));
    t.lines.push(format!("ADD r{odd}, r{odd}, r{odd}"));
    t.lines.push(format!("NE r{odd}, r{q}, r{odd}"));
    let skip_dup = super::super::flow::hole(t);
    t.lines.push(format!("ADD r{m}, r{m}, r{b}"));
    let done = t.pc();
    super::super::flow::fill(t, skip_dead, format!("JUMP #{done}"));
    super::super::flow::fill(t, skip_dup, format!("JUMP_IF r{odd}, #{done}"));
    Ok(())
}

/// [`bit_of`] for a seat held in register `r{seat}` (used by `reveal_set::tops_kept`).
pub(in crate::routine) fn bit_of_seat(mask: u8, seat: u8, t: &mut Text<'_>) -> Result<u8, Refusal> {
    bit_of(mask, &format!("r{seat}"), t)
}

/// `Cond::Kept(p)`: the register with 1 when `p` is in the set, else 0.
pub(in crate::routine) fn test(p: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    let m = t.kept_players.ok_or("compile:kept players not found")?;
    let s = player(p, t)?;
    // Wrong compile (scenario mutant, CR 608.2c): every player is in it.
    if crate::toggle::on("kept-players-are-all") {
        let r = t.reg()?;
        t.lines.push(format!("LOAD r{r}, #1"));
        return Ok(format!("r{r}"));
    }
    let r = bit_of(m, &s, t)?;
    Ok(format!("r{r}"))
}

/// A register with 1 when the seat `s` has its bit in `mask`, else 0: the low bit of
/// `mask / bit`.
pub(super) fn bit_of(mask: u8, s: &str, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let (bit, odd) = (t.reg()?, t.reg()?);
    t.lines
        .push(format!("GET r{bit}, {s}, #{}", prop::SEAT_BIT));
    t.lines.push(format!("DIV r{bit}, r{mask}, r{bit}"));
    t.lines.push(format!("DIV r{odd}, r{bit}, #2"));
    t.lines.push(format!("ADD r{odd}, r{odd}, r{odd}"));
    t.lines.push(format!("NE r{odd}, r{bit}, r{odd}"));
    Ok(odd)
}
