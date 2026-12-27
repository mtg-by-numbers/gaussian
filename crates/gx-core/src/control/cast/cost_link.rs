//! `gx-core::control::cast::cost_link`: a card exiled to pay a spell's cost is
//! linked to the permanent the spell becomes (CR 607.2q, 400.7).
//!
//! [`write`] gives the exiled card a `LINK` row (link id `0`, which `LINKED_SET`
//! reads) valued with the spell's tag, only for a face that reads such cards
//! (a `LINKED_SET` in its routines); [`delve`] and `costs::resumed` do so for a delve
//! batch and a replaced exile. [`carry`] re-points each row at the permanent when the
//! spell resolves; a countered spell never gets there. None is capped: a full pool
//! or buffer is a counted stall.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::op::{Opcode, d02_ir_program_filters::Op};
use gx_prog::spell::MAX_TRIGGERS;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::super::step::Proposed;
use super::super::{Ctx, GameStore, StepError};
use crate::marks::used_rows;
use crate::trigger::link::tag;

/// The link id the face's own exile reads (`gx-front`'s `filter::linked_set`).
const FACE_LINK: u32 = 0;

/// Whether spell `o`'s face has a routine that reads the cards exiled with it
/// (`LINKED_SET`, CR 607.2q).
fn reads<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> bool {
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return false;
    };
    let (p, c, f) = (cx.env.derive.prog, s.card, s.face);
    let has = |ops: &[Op]| ops.iter().any(|op| op.is(Opcode::LinkedSet));
    p.spell(c, f).is_some_and(|x| has(x.ops))
        || (0..MAX_TRIGGERS)
            .map_while(|i| p.trigger(c, f, i))
            .any(|t| has(t.effect.ops))
        || (0..u8::MAX)
            .map_while(|i| p.ability(c, f, i))
            .any(|a| has(a.effect.ops))
}

/// Links the card now in exile slot `si`, paid for spell `o`, to it (CR 607.2q).
pub(super) fn write<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    si: usize,
) -> Result<(), StepError> {
    let r = cx.g.regions();
    let Some(s) = r.slots.get(si).filter(|s| s.zone == zone::exile(r.n)) else {
        return Ok(());
    };
    let card = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    };
    if gx_state::mutant::on("cost-exile-unlinked") || !reads(cx, o) {
        return Ok(());
    }
    let b = cx.batch()?;
    let to = FACE_LINK | u32::from(tag(o.to_u32())) << 16;
    cx.emit_with(
        &Event::new(K::LinkSet, b).with_a(card.to_u32()).with_b(to),
        &[],
    )?;
    Ok(())
}

/// Links the cards of a delve pick list's `n` staged exile rows to the spell of
/// the `Cast` frame `dest` (CR 702.66a, 607.2q). A batch held in a `Replace`
/// frame cannot be: for a reading face that is a counted stall, never a short list.
pub(crate) fn delve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    n: usize,
    done: Proposed,
) -> Result<(), StepError> {
    let Some(f) = cx
        .frame(dest)
        .filter(|f| f.kind == super::super::FrameKind::Cast)
    else {
        return Ok(());
    };
    let o = super::obj(cx, f);
    if !reads(cx, o) {
        return Ok(());
    }
    if done == Proposed::Suspended {
        return Err(StepError::Stall(gx_state::journal::CapacityExceeded {
            what: gx_state::journal::Capacity::ReplStaging,
            need: n as u32,
            free: 0,
        }));
    }
    for i in 0..n {
        let Some(slot) = cx.env.staged.get(i).map(|e| ObjRef::from_u32(e.a).slot) else {
            continue;
        };
        write(cx, o, usize::from(slot))?;
    }
    Ok(())
}

/// Whether `ev` is a carried `CONVOKED` link row naming the entering permanent
/// (CR 702.51c, 400.7).
pub(crate) fn is_convoked_carry(ev: &Event) -> bool {
    ev.event_kind() == Some(K::LinkSet) && ev.b as u16 == crate::marks::link::CONVOKED
}

/// What a permanent spell takes from its casting: mana spent, convoking
/// creatures, cards exiled to pay.
pub(crate) fn carry_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    dest: u8,
    staged: &mut usize,
) -> Result<(), StepError> {
    if cx.env.derive.prog.has_mana_spent() {
        crate::mana::spent::carry(cx, o, dest, staged)?;
    }
    carry_convoked(cx, o, dest, staged)?;
    carry(cx, o, dest, staged)
}

/// Copies the `CONVOKED` rows of spell `o` onto the permanent it becomes on
/// the battlefield (CR 702.51c, 400.7).
fn carry_convoked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    dest: u8,
    staged: &mut usize,
) -> Result<(), StepError> {
    if dest != zone::battlefield(cx.layout_seats())
        || gx_state::mutant::on("convoked-not-carried-on-entry")
    {
        return Ok(());
    }
    {
        let r = cx.g.regions();
        if crate::control::step::none_used(r.links_free, r.links.len()) {
            return Ok(());
        }
    }
    let old = o.to_u32();
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    }
    .to_u32();
    let mut from = 0usize;
    loop {
        let hit = {
            let r = cx.g.regions();
            used_rows(r.links_free, r.links.len())
                .filter(|&i| i >= from)
                .find_map(|i| {
                    let rec = r.links.get(i)?;
                    (rec.owner == old && rec.link == crate::marks::link::CONVOKED)
                        .then_some((i, rec.value))
                })
        };
        let Some((i, tag_val)) = hit else {
            return Ok(());
        };
        from = i + 1;
        let ev = Event::new(K::LinkSet, 0)
            .with_a(me)
            .with_b(u32::from(crate::marks::link::CONVOKED) | u32::from(tag_val) << 16)
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        crate::control::step::stage(cx, *staged, ev)?;
        *staged += 1;
    }
}

/// Re-points the rows of spell `o`'s paid cards at its permanent (CR 607.2q, 400.7).
/// A card that left exile is a new object, and a token exiled to pay is gone at the next
/// check (CR 400.7, 111.7): its row names nothing, and is not carried.
fn carry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    dest: u8,
    staged: &mut usize,
) -> Result<(), StepError> {
    if dest != zone::battlefield(cx.layout_seats()) {
        return Ok(());
    }
    {
        let r = cx.g.regions();
        if crate::control::step::none_used(r.links_free, r.links.len()) {
            return Ok(());
        }
    }
    let old = tag(o.to_u32());
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    let value = u32::from(tag(me.to_u32())) << 16;
    let mut from = 0usize;
    loop {
        let hit = {
            let r = cx.g.regions();
            used_rows(r.links_free, r.links.len())
                .filter(|&i| i >= from)
                .find_map(|i| {
                    let rec = r.links.get(i)?;
                    (u32::from(rec.link) == FACE_LINK && rec.value == old).then_some((i, rec.owner))
                })
        };
        let Some((i, card)) = hit else {
            return Ok(());
        };
        from = i + 1;
        let gone = {
            let r = cx.g.regions();
            gx_state::store::resolve(r.slots, ObjRef::from_u32(card)).is_none()
        };
        if gone {
            // Engine point (CR 607.2q, wrong): the cards after it are not carried either.
            if gx_state::mutant::on("cost-link-ends-at-a-gone-card") {
                return Ok(());
            }
            continue;
        }
        let ev = Event::new(K::LinkSet, 0)
            .with_a(card)
            .with_b(FACE_LINK | value);
        crate::control::step::stage(cx, *staged, ev)?;
        *staged += 1;
    }
}
