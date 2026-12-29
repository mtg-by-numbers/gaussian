//! `gx-core::control::cast::until_cast`: the end of the effects that last until a card is cast from exile
//! (`dur::UNTIL_CAST`, CR 611.2a).
//!
//! Such an effect ends as the spell becomes cast (CR 601.2i), not as the card is put on the stack: a mana
//! ability the effect gives can still pay for that very spell, and a cast that turns out illegal is
//! undone and has ended nothing (CR 734.1). It doesn't wait for the spell to resolve.
//!
//! Cost: one count in the store's header while no such kind of record is live.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_state::event::emit::dur;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::next_incarnation;

use super::costmods;
use crate::control::{Ctx, GameStore, StepError};

/// Ends what lasts until the card that is the spell `o` now was cast from exile, and uses up the
/// rules about the next spell its caster casts.
#[inline]
pub(super) fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if prog.has_turn_rules() || crate::control::player_rules::can_give(prog) {
        next_spell(cx, o)?;
    }
    if cx.g.regions().header.ce_watch == 0 {
        return Ok(());
    }
    end_cold(cx, o)
}

#[cold]
#[inline(never)]
fn end_cold<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    // Engine point (CR 611.2a): wrong, the cast does not end it.
    if gx_view::ce::never_ends() {
        return Ok(());
    }
    // The spell is the next object after the card in exile (CR 400.7); a card that left exile another way
    // and is cast from elsewhere is not.
    let of = |until: u32| {
        let was = ObjRef::from_u32(until);
        // Engine point (CR 611.2a): wrong, any cast ends it.
        was.slot == o.slot && next_incarnation(was.incarnation) == o.incarnation
            || gx_state::mutant::on("until-cast-of-any-card")
    };
    let (mut batch, mut from) = (None, 0);
    loop {
        let r = cx.g.regions();
        let found = crate::marks::used_rows(r.ce_free, r.ce.len()).find(|&k| {
            k >= from
                && r.ce
                    .get(k)
                    .is_some_and(|x| x.dur_kind == dur::UNTIL_CAST && of(x.until))
        });
        let Some(k) = found else {
            return Ok(());
        };
        let b = match batch {
            Some(b) => b,
            None => cx.batch()?,
        };
        batch = Some(b);
        cx.emit_with(&Event::new(K::CeEnd, b).with_c(k as u32), &[])?;
        from = k + 1;
    }
}

/// Uses up all that is about the caster's next spell and covers the spell `o` (CR 601.2i, 611.2a: two such
/// rules are both about this spell), whenever it was cast: the rows of the turn, and the effects that
/// lower its cost ([`costmods::Active::next_used`]). It marks the spell when a row says that it can't be
/// countered.
#[cold]
#[inline(never)]
fn next_spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    use crate::marks::{link, turn_rule};
    use gx_prog::player_rule::{kind::CANT_BE_COUNTERED, spells};
    let prog = cx.env.derive.prog;
    let rows = prog.has_turn_rules() && crate::marks::any_mark(cx.g, link::TURN_RULE_PAGE);
    let r = cx.g.regions();
    let costs = crate::control::player_rules::seats_have(prog, (r.ce, r.ce_free));
    if !rows && !costs {
        return Ok(());
    }
    if costs {
        next_cost(cx, o)?;
    }
    if !rows {
        return Ok(());
    }
    let Some((_, seat, mask, copy)) = turn_rule::spell_at(cx.g, prog, usize::from(o.slot)) else {
        return Ok(());
    };
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return Ok(());
    };
    let types = turn_rule::types_at(prog, (s.status, s.card, s.face));
    let up = s.status & gx_state::zone::status::FACE_DOWN == 0;
    let would = costmods::as_spell(cx, seat, (o.slot, s.face), (!up).then_some(s.down));
    let kinds = turn_rule::Kinds::of(prog, up.then_some((s.card, s.face)), would.as_ref());
    let (mut batch, mut from, mut shield) = (None, 0, false);
    while let Some(row) = turn_rule::next_row(cx.g, prog, (seat, from), (types, &kinds)) {
        let b = match batch {
            Some(b) => b,
            None => cx.batch()?,
        };
        batch = Some(b);
        // Engine point (CR 611.2a): wrong, the rule covers every later spell too.
        if !gx_state::mutant::on("next-uncounterable-not-used-up") {
            used_up(cx, b, row)?;
        }
        shield |= row.n & spells::AS_FLASH == 0;
        from = row.at + 1;
    }
    // CR 707.12: a copy that is cast was cast, so this turn's rule covers it; the mark says so, as a
    // copy put straight on the stack (CR 707.10) never comes here.
    if !shield && copy && turn_rule::any(cx.g, seat, CANT_BE_COUNTERED, |n| n & mask != 0) {
        shield = true;
    }
    if shield {
        let b = match batch {
            Some(b) => b,
            None => cx.batch()?,
        };
        let ev = Event::new(K::LinkSet, b)
            .with_a(o.to_u32())
            .with_b(u32::from(link::SPELL_UNCOUNTERABLE) | 1 << 16);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// Ends each effect that lowers the cost of the caster's next spell and covers the spell `o`.
fn next_cost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    // Engine point (CR 611.2a): wrong, it lowers the cost of every later spell too.
    if gx_state::mutant::on("next-spell-cost-not-used-up") {
        return Ok(());
    }
    let caster = cx.g.regions().slots.get(usize::from(o.slot));
    let Some(caster) = caster.map(|s| s.controller()) else {
        return Ok(());
    };
    let (mut batch, mut from) = (None, 0);
    while let Some(k) = costmods::Active::next_used(cx, (caster, o), from)? {
        let b = match batch {
            Some(b) => b,
            None => cx.batch()?,
        };
        batch = Some(b);
        cx.emit_with(&Event::new(K::CeEnd, b).with_c(k as u32), &[])?;
        // Engine point (CR 611.2a): wrong, of two such effects the second is kept for a later spell.
        if gx_state::mutant::on("next-spell-cost-uses-up-one") {
            return Ok(());
        }
        from = k + 1;
    }
    Ok(())
}

/// Clears the row, and the creature type beside it.
fn used_up<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    row: crate::marks::turn_rule::Next,
) -> Result<(), StepError> {
    use crate::marks::link::NEXT_SPELL_TYPE;
    let r = cx.g.regions();
    let ty = crate::marks::used_rows(r.links_free, r.links.len()).find(|&k| {
        r.links
            .get(k)
            .is_some_and(|x| x.link == NEXT_SPELL_TYPE && x.owner == row.owner)
    });
    for k in [Some(row.at), ty].into_iter().flatten() {
        cx.emit_with(&Event::new(K::LinkClear, b).with_c(k as u32), &[])?;
    }
    Ok(())
}
