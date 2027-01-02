//! `gx-core::control::cast::cost_link`: a card exiled to pay a spell's cost is
//! linked to the permanent the spell becomes (CR 607.2q, 400.7).
//!
//! [`write`] gives the exiled card a `LINK` row (link id `0`, which `LINKED_SET`
//! reads) valued with the spell's tag, only for a face that reads such cards
//! (a `LINKED_SET` in its routines); [`delve`] and `costs::resumed` do so for a delve
//! batch and a replaced exile. [`carry`] re-points each row at the permanent when the
//! spell resolves ([`carried`]), and [`copied`] links them to a copy of the spell too; a countered spell never gets there. None is capped: a full pool
//! or buffer is a counted stall. [`crafted`] does the same for the materials of a craft ability (CR 702.167c).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::op::{Opcode, d02_ir_program_filters::Op};
use gx_prog::spell::MAX_TRIGGERS;
use gx_state::event::emit::LINK_BY_VALUE;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;

use super::super::step::Proposed;
use super::super::{Ctx, GameStore, StepError};
use crate::marks::used_rows;
use crate::trigger::link::tag;

/// The link id the face's own exile reads (`gx-front`'s `filter::linked_set`).
const FACE_LINK: u32 = 0;

/// The link id of the materials of a craft ability (CR 702.167c).
const CRAFTED_WITH: u32 = gx_prog::enter::CRAFTED_WITH_LINK as u32;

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
    if gx_state::mutant::on("cost-exile-unlinked") || !reads(cx, o) {
        return Ok(());
    }
    link(cx, (o, FACE_LINK), si)
}

/// The object in slot `si` while it is in exile.
fn in_exile<G: GameStore>(g: &mut G, si: usize) -> Option<ObjRef> {
    let r = g.regions();
    let s = r.slots.get(si).filter(|s| s.zone == zone::exile(r.n))?;
    Some(ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    })
}

/// Links the card now in exile slot `si` to `o` under `id`, and with it the others of the merged or melded permanent that went
/// there as one: who refers to what was exiled refers to each of its cards (CR 607.3, 713.8c, 731.3c).
fn link<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, id): (ObjRef, u32),
    si: usize,
) -> Result<(), StepError> {
    let to = id | u32::from(tag(o.to_u32())) << 16;
    let r = cx.g.regions();
    let exile = zone::exile(r.n);
    let first = r.slots.get(si).map(|s| ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    });
    let mut card = in_exile(cx.g, si).map_or(0, ObjRef::to_u32);
    let mut from = 0;
    loop {
        if card != 0 {
            let row = Event::new(K::LinkSet, cx.batch()?);
            cx.emit_with(&row.with_a(card).with_b(to), &[])?;
        }
        // Engine point (CR 731.3c): wrong, the first card alone is what was exiled.
        if gx_state::mutant::on("merged-cost-links-one-card") {
            return Ok(());
        }
        let Some(first) = first else {
            return Ok(());
        };
        card = crate::act::lki::pile_other_in(cx.g, tag(first.to_u32()), exile, from);
        if card == 0 {
            return Ok(());
        }
        from = usize::from(ObjRef::from_u32(card).slot) + 1;
    }
}

/// Links the card in slot `si`, a material exiled to craft with the permanent that was `src`, to the card that
/// permanent becomes in exile: as the craft ability returns that one, the row goes with it ([`carried`]), so
/// that the back face finds what it was crafted with (CR 702.167c, 607.2a). Written for any craft, whatever its
/// own back face reads: a permanent may have the ability from what it copies. An exile that waits in a
/// `Replace` frame cannot be linked: a counted stall, never a short list.
pub(in crate::control) fn crafted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: u32,
    si: usize,
) -> Result<(), StepError> {
    // Engine point (CR 702.167c): wrong, the back face knows nothing of its materials.
    if gx_state::mutant::on("craft-materials-unlinked") {
        return Ok(());
    }
    if cx
        .top()
        .is_some_and(|f| f.kind == super::super::FrameKind::Replace)
    {
        return Err(StepError::Stall(gx_state::journal::CapacityExceeded {
            what: gx_state::journal::Capacity::ReplStaging,
            need: 1,
            free: 0,
        }));
    }
    // The permanent may be exiled before its materials or after them.
    let was = ObjRef::from_u32(src);
    let now = cx.g.regions().slots.get(usize::from(was.slot));
    let incarnation = match now.map(|s| s.incarnation) {
        Some(i) if i != was.incarnation => i,
        _ => zone::next_incarnation(was.incarnation),
    };
    link(cx, (ObjRef { incarnation, ..was }, CRAFTED_WITH), si)
}

/// The rows that link the cards exiled to pay for the spell `orig` to its copy `now` as well: a copy refers to what
/// paid for the original (CR 707.10, 607.2q). A card that has left exile since is no object any more (CR 400.7).
pub(crate) fn copied<'a>(
    slots: &'a [Slot],
    (links, free): (&'a [LinkedAbilityRecord], &'a [u32]),
    orig: ObjRef,
    now: ObjRef,
) -> impl Iterator<Item = Event> + 'a {
    let (of, to) = (tag(orig.to_u32()), u32::from(tag(now.to_u32())) << 16);
    // Engine point (CR 707.10): wrong, a copy refers to none of them.
    let of = (!gx_state::mutant::on("copy-forgets-the-card-its-cost-exiled")).then_some(of);
    used_rows(free, links.len())
        .filter_map(|i| links.get(i))
        .filter(move |l| u32::from(l.link) == FACE_LINK && Some(l.value) == of)
        .filter(|l| resolve(slots, ObjRef::from_u32(l.owner)).is_some())
        .map(move |l| {
            Event::new(K::LinkSet, 0)
                .with_a(l.owner)
                .with_b(FACE_LINK | to)
                .with_cause(LINK_BY_VALUE)
        })
}

/// The rows that say of the copy `now` what convoked the spell `orig` (CR 702.51c): the creatures that paid for the
/// original are those the copy refers to (CR 707.10).
pub(crate) fn copied_convoke<'a>(
    (links, free): (&'a [LinkedAbilityRecord], &'a [u32]),
    orig: ObjRef,
    now: ObjRef,
) -> impl Iterator<Item = Event> + 'a {
    let link = crate::marks::link::CONVOKED;
    // Engine point (CR 707.10): wrong, nothing convoked the copy.
    let of =
        (!gx_state::mutant::on("copy-forgets-what-convoked-its-original")).then_some(orig.to_u32());
    used_rows(free, links.len())
        .filter_map(|i| links.get(i))
        .filter(move |l| l.link == link && Some(l.owner) == of)
        .map(move |l| {
            Event::new(K::LinkSet, 0)
                .with_a(now.to_u32())
                .with_b(u32::from(link) | u32::from(l.value) << 16)
                .with_cause(LINK_BY_VALUE)
        })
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
/// The row of a card that left exile, or of a token exiled to pay, ended at the check before the
/// spell resolved ([`crate::control::links`], CR 400.7, 111.7).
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
    // Staging writes no row, so the rows stand still.
    for k in 0.. {
        let r = cx.g.regions();
        let Some(ev) = carried((r.links, r.links_free), o).nth(k) else {
            break;
        };
        crate::control::step::stage(cx, *staged, ev)?;
        *staged += 1;
    }
    Ok(())
}

/// The rows that re-point the cards linked to `o` at the object its next move makes of it (CR 400.7).
pub(crate) fn carried<'a>(
    (links, free): (&'a [LinkedAbilityRecord], &'a [u32]),
    o: ObjRef,
) -> impl Iterator<Item = Event> + 'a {
    let old = tag(o.to_u32());
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    let value = u32::from(tag(me.to_u32())) << 16;
    let rows = move || used_rows(free, links.len()).filter_map(|i| links.get(i));
    rows()
        .filter(move |l| matches!(u32::from(l.link), FACE_LINK | CRAFTED_WITH) && l.value == old)
        .map(move |l| {
            // The card is linked to a copy of the spell too (`copied`): this row alone moves on. The spell's own
            // ends at the next check (`control::links`).
            let of_it = |r: &&LinkedAbilityRecord| r.owner == l.owner && r.link == l.link;
            let shared = rows().filter(of_it).count() > 1;
            Event::new(K::LinkSet, 0)
                .with_a(l.owner)
                .with_b(u32::from(l.link) | value)
                .with_cause(if shared { LINK_BY_VALUE } else { 0 })
        })
}
