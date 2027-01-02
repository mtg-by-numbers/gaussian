//! `gx-compile::routine::play_shown`: the cast of cards a reveal or a move left in a set register,
//! or of a card the text names (CR 608.2g, 118.9, 202.3), as routine ops. The reveals are
//! [`reveal_set`](super::reveal_set)'s.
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
//! What a cast leaves for a later read ("the spells cast this way") is a set register of its own: the stack
//! after it without the stack before it ([`spells`]).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, results, sacrifice};
use crate::effects::{CAST_ANY, CAST_FREE, CAST_ONE, NO_CAP};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Prop, Zone};
use gx_ir::play::PlayCards;
use gx_ir::value::Cmp;

/// Compiles `PlayCards`: of the cards a reveal left in a set register ([`cast`]), else the
/// cast of a zone's cards.
pub(super) fn play(x: &PlayCards, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !super::look_back::casts_read(t) {
        return may_cast(x, false, c, t);
    }
    let set = sacrifice::free_set_past_library(t, "play cards")?;
    t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    // Wrong compile (scenario mutant, CR 608.2c): a spell that was on the stack before counts too.
    if !crate::toggle::on("spells-cast-this-way-are-the-stack") {
        spells(set, c, t)?;
    }
    may_cast(x, false, c, t)?;
    spells(set, c, t)?;
    // Wrong compile (scenario mutant, CR 608.2c): nothing is known of the spells cast.
    if crate::toggle::on("spells-cast-this-way-forgotten") {
        t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    }
    results::leave(t, t.this_way.at, results::Place::Set(set));
    Ok(())
}

/// Puts everything on the stack into set register `set`, but takes out what is in it: run before and after
/// the casts it leaves the spells cast. Nobody has priority while cards are cast during a resolution (CR
/// 608.2g), so nothing else is put onto the stack, and what leaves it leaves every set (CR 400.7).
fn spells(set: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    let there = super::filter_ref(c, &Filter::Zone(Zone::Stack), t)?;
    let (o, had) = (t.reg()?, t.reg()?);
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("IN_SET r{had}, s{set}, r{o}"));
    t.lines.push(format!("SET_ADD s{set}, r{o}, #0"));
    let next = t.pc() + 2;
    t.lines.push(format!("JUMP_IF_NOT r{had}, #{next}"));
    t.lines.push(format!("SET_ADD s{set}, r{o}, #1"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{o}, {there}, #{end}");
    }
    t.release(mark, c);
    Ok(())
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
        | ObjRef::SourceBecame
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
    if (!x.free && (!may || any)) || !(x.count == 1 || any) || t.batched || c.in_mana_ability() {
        return Err("engine:play cards set".into());
    }
    // CR 400.7e: the source's own card after its move in this body, found by FOLLOW.
    let card = match o {
        ObjRef::SourceBecame if crate::toggle::on("source-became-cast-as-old-source") => {
            super::guards::resolve_obj(ObjRef::Source, t)?
        }
        ObjRef::SourceBecame => super::follow::source_destination(t)?,
        o => super::guards::resolve_obj(o, t)?,
    };
    if x.spell_filter.is_some() || crate::effects::exiles_some(x).is_some() {
        let f = x.spell_filter.as_ref().unwrap_or(&Filter::Any);
        return crate::effects::cast_among(x, may && !any, f, c, t, |_, pick, _, t| {
            t.lines.push(format!("SET_ADD s{pick}, {card}, #0"));
            Ok(())
        });
    }
    let (by, cap) = crate::effects::cast_by(x, may, NO_CAP.into(), c, t)?;
    let pick = if any {
        sacrifice::free_pair(t, "play cards")?
    } else {
        sacrifice::free_set(t, "play cards")?
    };
    // Wrong compile (CR 118.9): drops free-cast flag so the card costs its mana cost.
    let paid = crate::toggle::on("exiled-play-cards-not-free");
    let asked = crate::effects::asked_flags(x, may && !any)? & !(u16::from(paid) * CAST_FREE);
    t.lines.push(format!("SET_OP s{pick}, s{pick}, #0"));
    t.lines.push(format!("SET_ADD s{pick}, {card}, #0"));
    crate::effects::copy_cards(x, pick, c, t)?;
    let flags = asked | many(any, pick, t) | by;
    t.lines.push(format!("CAST s{pick}, #{flags}, {cap}"));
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
    if (!x.free && (!may || any)) || t.batched || c.in_mana_ability() {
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
            let asked = crate::effects::asked_flags(x, may)?;
            (NO_CAP.to_owned(), asked | CAST_ONE)
        }
        Some(v) => {
            let (cap, _) = super::m1p::reveal::cast_cap(Some(v), c, t)?;
            let cap = cap.ok_or_else(|| Refusal::from("engine:play cards set"))?;
            // "You may cast a spell from among them": one choice among them all, or none (CR 608.2c).
            (cap, crate::effects::asked_flags(x, true)? | CAST_ONE)
        }
    };
    let (by, cap) = crate::effects::cast_by(x, may, cap, c, t)?;
    if let Some(card) = one {
        t.lines.push(format!("SET_OP s{pick}, s{pick}, #0"));
        t.lines.push(format!("SET_ADD s{pick}, r{card}, #0"));
    } else {
        t.lines.push(format!("SET_OP s{pick}, s{reg}, #1"));
    }
    crate::effects::copy_cards(x, pick, c, t)?;
    t.lines
        .push(format!("CAST s{pick}, #{}, {cap}", flags | by));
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
