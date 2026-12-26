//! `gx-compile::routine::cast_permit`: a cast permission for the turn
//! (CR 601.3, 601.2f).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `MayCastThisTurn(o)` | `MAY_CAST o` | 601.3 |
//! | `MayPlayThisTurn(Moved(k) \| MovedWhere(k, f), cast_only)` after a mill `k` | `MAY_PLAY o, #cast_only` for each card the mill put in a graveyard that passes `f` | 305.1, 601.3, 701.17a |
//! | `Library::MayPlayLinked { link, until, cast_only, owned }` | `LINKED_SET s0, #link`; for each card (that the controller owns, when `owned`) `MAY_PLAY o, #flags` | 607.2a, 305.1, 601.3, 611.2a |
//!
//! The permission's one instruction records that its controller may cast the
//! card `o` names from its graveyard until the turn ends: `MAY_CAST` marks
//! the card for the ability's controller (`gx-core`'s
//! `marks::link::CAST_THIS_TURN`), and the cast listing offers it from then
//! on at its own mana cost and with its normal timing
//! (`gx-core`'s `control::cast::origin`). Nothing else is priced here: the
//! permission names no cost to replace (CR 118.9 does not apply), so stage 5
//! locks the card's printed cost.
//!
//! The operand is an object the `Resolve` frame has already rechecked
//! (CR 608.2b): a card that left the graveyard before this resolved is a new
//! object, and the op does nothing for it (CR 400.7).

use super::guards::resolve_obj;
use super::{Compiled, Text, filter_ref_regs};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation};
use gx_ir::library::{Library, PlayUntil};

/// Compiles the permission `o` grants into `t`.
pub(super) fn line(o: ObjRef, _c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let card = resolve_obj(o, t)?;
    t.lines.push(format!("MAY_CAST {card}"));
    Ok(())
}

/// Compiles a play permission of `Library` (CR 305.1, 601.3, 611.2a).
pub(super) fn permit(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match x {
        Library::MayPlayLinked { .. } => play_linked(x, c, t),
        _ => play_until(x, t),
    }
}

/// Compiles `Library::MayPlayUntil` (CR 305.1, 601.3, 611.2a): marks one card
/// in exile (or a graveyard) playable for `until` with `MAY_PLAY`.
fn play_until(x: &Library, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::MayPlayUntil {
        card,
        until,
        cast_only,
    } = *x
    else {
        return Err("compile:not a play permission".into());
    };
    let obj = resolve_obj(card, t)?;
    // Wrong compile (CR 611.2a): permission expires this turn instead of later.
    let window = if crate::toggle::on("may-play-until-this-turn") {
        0u8
    } else {
        match until {
            PlayUntil::ThisTurn => 0,
            PlayUntil::EndOfYourNextTurn => 1,
            PlayUntil::YourNextEndStep => 2,
        }
    };
    let flags = (window << 1) | u8::from(cast_only);
    t.lines.push(format!("MAY_PLAY {obj}, #{flags}"));
    Ok(())
}

/// `MAY_PLAY`'s flags: the window in bits 1-2, cast only in bit 0.
fn flags(until: PlayUntil, cast_only: bool) -> u8 {
    let window = match until {
        PlayUntil::ThisTurn => 0u8,
        PlayUntil::EndOfYourNextTurn => 1,
        PlayUntil::YourNextEndStep => 2,
    };
    (window << 1) | u8::from(cast_only)
}

/// Compiles `Library::MayPlayLinked` (CR 607.2a, 305.1, 601.3, 611.2a): the
/// cards in exile linked to the source under `link` as it resolves, each
/// (the controller's own, when `owned`) marked playable with `MAY_PLAY`.
fn play_linked(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::MayPlayLinked {
        link,
        until,
        cast_only,
        owned,
    } = *x
    else {
        return Err("compile:not a play permission".into());
    };
    if t.found_live {
        return Err("engine:linked set in a batch".into());
    }
    let mark = t.next;
    let flt = if owned {
        Some(filter_ref_regs(c, &Filter::Owner(Relation::You), t)?)
    } else {
        None
    };
    let link = super::linked::mapped(link);
    let o = t.reg()?;
    let yes = t.reg()?;
    t.lines.push(format!("LINKED_SET s0, #{link}"));
    let head = t.pc();
    t.lines.push(String::new());
    let skip = t.pc();
    if let Some(f) = &flt {
        t.lines.push(format!("TEST r{yes}, {f}, r{o}"));
        t.lines.push(String::new());
    }
    t.lines
        .push(format!("MAY_PLAY r{o}, #{}", flags(until, cast_only)));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    if flt.is_some()
        && let Some(l) = t.lines.get_mut(skip + 1)
    {
        *l = format!("JUMP_IF_NOT r{yes}, #{next}");
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}

/// Compiles the play permission over the cards a mill moved (CR 305.1, 601.3):
/// one `MAY_PLAY` per card still in the public zone it went to (CR 701.17c).
/// Any other set refuses.
pub(super) fn play(
    set: &ObjSet,
    cast_only: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (k, f) = match set {
        ObjSet::Moved(k) => (*k, Filter::Any),
        ObjSet::MovedWhere(k, f) => (*k, (**f).clone()),
        _ => return Err(super::sacrifice::THIS_WAY.into()),
    };
    if super::results::facts(k, t) & super::results::fact::MILLED == 0 {
        return Err(super::sacrifice::THIS_WAY.into());
    }
    super::mill_this_way::each_moved(k, &f, false, c, t, |o| {
        format!("MAY_PLAY {o}, #{}", u8::from(cast_only))
    })
}
