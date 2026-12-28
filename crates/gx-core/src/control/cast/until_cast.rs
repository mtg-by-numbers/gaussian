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

use crate::control::{Ctx, GameStore, StepError};

/// Ends what lasts until the card that is the spell `o` now was cast from exile, and uses up the
/// rules about the next spell its caster casts.
#[inline]
pub(super) fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    if cx.env.derive.prog.has_turn_rules() {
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

/// Uses up each of the caster's "the next spell can't be countered" rows that covers the spell `o`
/// (CR 601.2i, 611.2a: two such rules are both about this spell) and marks the spell.
#[cold]
#[inline(never)]
fn next_spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    use crate::marks::{link, turn_rule};
    use gx_prog::player_rule::kind::{CANT_BE_COUNTERED, NEXT_UNCOUNTERABLE};
    if !crate::marks::any_mark(cx.g, link::TURN_RULE_PAGE) {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let Some((_, seat, mask, copy)) = turn_rule::spell_at(cx.g, prog, usize::from(o.slot)) else {
        return Ok(());
    };
    let (id, want) = turn_rule::pack(seat, NEXT_UNCOUNTERABLE, 0);
    let (mut batch, mut from) = (None, 0);
    loop {
        let r = cx.g.regions();
        let found = crate::marks::used_rows(r.links_free, r.links.len()).find(|&k| {
            k >= from
                && r.links.get(k).is_some_and(|x| {
                    x.link == id && x.value & 0x7F == want && (x.value >> 7) & mask != 0
                })
        });
        let Some(k) = found else {
            break;
        };
        let b = match batch {
            Some(b) => b,
            None => cx.batch()?,
        };
        batch = Some(b);
        // Engine point (CR 611.2a): wrong, the rule covers every later spell too.
        if !gx_state::mutant::on("next-uncounterable-not-used-up") {
            cx.emit_with(&Event::new(K::LinkClear, b).with_c(k as u32), &[])?;
        }
        from = k + 1;
    }
    // CR 707.12: a copy that is cast was cast, so this turn's rule covers it; the mark says so, as a
    // copy put straight on the stack (CR 707.10) never comes here.
    if batch.is_none() && copy && turn_rule::any(cx.g, seat, CANT_BE_COUNTERED, |n| n & mask != 0) {
        batch = Some(cx.batch()?);
    }
    if let Some(b) = batch {
        let ev = Event::new(K::LinkSet, b)
            .with_a(o.to_u32())
            .with_b(u32::from(link::SPELL_UNCOUNTERABLE) | 1 << 16);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}
