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
//! `PlayCards { set: Moved(i) }` (the cast of the revealed card, inside a "you may"): the
//! reveal's set copied into a free set register (`SET_OP sP, sN, #1`, so `sN` stays the
//! reveal's and a later reader still finds it), `CAST sP, #(CAST_FREE | CAST_ONE), #65535`.
//! `PlayCards { set: MovedWhere(i, ManaValue <= v) }` ("you may cast it if its mana value is
//! at most `v`"): the same copy, the number `v` read once as the cast is offered
//! ([`cast_cap`](super::m1p::reveal::cast_cap), CR 608.2h), `CAST sP, #(CAST_FREE | CAST_MAY), v`:
//! the cap is of the spell as cast (CR 202.3, 118.9), so a card with two halves is cast as the
//! half that fits, and nothing is offered when no face does. A card cast is a new object
//! (CR 400.7): a later reader of the set finds it no more; one not cast is found in the library.
//!
//! "Any number of" them, free, is `CAST_ANY` over the cards that pass, with its pick list in the
//! register after. One card the text names (a target, the source, a card just exiled) is a set of one.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::library::look::{each_in, reveal_mask};
use super::{Compiled, Text, player, sacrifice};
use crate::effects::{CAST_ANY, CAST_FREE, CAST_ONE};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Prop};
use gx_ir::play::PlayCards;
use gx_ir::value::Cmp;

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
    each_in(reg, r, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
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

/// Compiles `PlayCards`: of the cards a reveal left in a set register ([`cast`]), else the
/// cast of a zone's cards.
pub(super) fn play(x: &PlayCards, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    may_cast(x, false, c, t)
}

/// A `PlayCards` that is the one cast of a "you may cast it" (CR 608.2g): the
/// pick list of a zone's cards, or of the cards a move left, posed only when
/// one can be cast (CR 608.2d), at its cost unless `free`.
pub(super) fn may_cast(
    x: &PlayCards,
    ask: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let Some(r) = super::results::read(&x.set) {
        cast(r, x, ask, c, t)
    } else if let ObjSet::One(
        o @ (ObjRef::Exiled(_)
        | ObjRef::Target(_)
        | ObjRef::TargetBecame(_)
        | ObjRef::Source
        | ObjRef::GrantingObject),
    ) = x.set
    {
        cast_object(o, x, ask, c, t)
    } else {
        crate::effects::play_cards(x, ask, c, t)
    }
}

/// Compiles a `PlayCards` over one card the text names: the card exiled from the top of a
/// library, a target, the source itself or the card that gave the ability (CR 118.9, 608.2g, 608.2d,
/// 702.99a).
fn cast_object(
    o: ObjRef,
    x: &PlayCards,
    may: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // More than one of them only as copies of the card (CR 707.12).
    let any = x.count == u8::MAX && x.copies.is_some();
    if (!x.free && (!may || any)) || !(x.count == 1 || any) || t.batched || !c.adds.is_empty() {
        return Err("engine:play cards set".into());
    }
    let card = super::guards::resolve_obj(o, t)?;
    let pick = if any {
        sacrifice::free_pair(t, "play cards")?
    } else {
        sacrifice::free_set(t, "play cards")?
    };
    // Wrong compile (CR 118.9): drops free-cast flag so the card costs its mana cost.
    let paid = crate::toggle::on("exiled-play-cards-not-free");
    let asked = crate::effects::asked_flags(x, may && !any) & !(u16::from(paid) * CAST_FREE);
    t.lines.push(format!("SET_OP s{pick}, s{pick}, #0"));
    t.lines.push(format!("SET_ADD s{pick}, {card}, #0"));
    crate::effects::copy_cards(x, pick, c, t)?;
    let flags = asked | many(any, pick, t);
    t.lines.push(format!("CAST s{pick}, #{flags}, #65535"));
    Ok(())
}

/// The flag of `CAST` for any number of the cards of `pick`, whose pick list is the register after
/// it, or for one of them.
fn many(any: bool, pick: u8, t: &mut Text<'_>) -> u16 {
    if any {
        // Names the pick list, so the routine's set count holds it.
        t.lines.push(format!("SET_OP s{0}, s{0}, #0", pick + 1));
        CAST_ANY
    } else {
        CAST_ONE
    }
}

/// Compiles a `PlayCards` of the cards a reveal left in set register `sN`.
pub(super) fn cast(
    r: super::results::Read<'_>,
    x: &PlayCards,
    may: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let any = x.count == u8::MAX;
    if (!x.free && (!may || any)) || t.batched || !c.adds.is_empty() {
        return Err("engine:play cards set".into());
    }
    if x.count != 1 {
        return cast_filtered(r.k, r.filter_or_any(), (x, may && !any), c, t);
    }
    let cap = match r.filter {
        None => None,
        Some(Filter::Compare(Prop::ManaValue, Cmp::Le, v)) if x.free && !may => Some(v),
        Some(f) if may => return cast_filtered(r.k, f, (x, true), c, t),
        Some(_) => return Err("engine:play cards set".into()),
    };
    // CR 608.2c, 608.2g: the one card a search found and exiled is in a register of its own.
    let one = r.card(t);
    let reg = if one.is_some() { 0 } else { r.set(t)? };
    let pick = sacrifice::free_set(t, "play cards")?;
    let (cap, flags) = match cap {
        // CR 118.9, 608.2g: one cast of the card, the caster's choice.
        None => {
            let asked = crate::effects::asked_flags(x, may);
            ("#65535".to_owned(), asked | CAST_ONE)
        }
        Some(v) => {
            let (cap, _) = super::m1p::reveal::cast_cap(Some(v), c, t)?;
            let cap = cap.ok_or_else(|| Refusal::from("engine:play cards set"))?;
            // "You may cast a spell from among them": one choice among them all, or none (CR 608.2c).
            (cap, crate::effects::asked_flags(x, true) | CAST_ONE)
        }
    };
    if let Some(card) = one {
        t.lines.push(format!("SET_OP s{pick}, s{pick}, #0"));
        t.lines.push(format!("SET_ADD s{pick}, r{card}, #0"));
    } else {
        t.lines.push(format!("SET_OP s{pick}, s{reg}, #1"));
    }
    crate::effects::copy_cards(x, pick, c, t)?;
    t.lines.push(format!("CAST s{pick}, #{flags}, {cap}"));
    Ok(())
}

/// Filters moved set `k` by `f` into a free set register and casts of those (CR 608.2g).
fn cast_filtered(
    k: u8,
    f: &Filter,
    (x, may): (&PlayCards, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Wrong compile (mutant `exiled-cast-ignores-filter`): drop the card filter.
    let f = if crate::toggle::on("exiled-cast-ignores-filter") {
        &Filter::Any
    } else {
        f
    };
    crate::effects::cast_among(x, may, f, c, t, |card, pick, c, t| {
        super::mill_this_way::each_moved(k, card, false, c, t, |o| {
            format!("SET_ADD s{pick}, {o}, #0")
        })
    })
}
