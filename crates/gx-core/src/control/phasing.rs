//! Phasing at the untap step (CR 502.1, 610.4a, 702.26): the first turn-based
//! action of the untap step, before the permanents untap (CR 502.3).
//!
//! [`untap`] proposes one event batch: every phased-in permanent with
//! phasing the active seat controls phases out, and every phased-out
//! permanent that phased out under the active seat's control phases in, all
//! simultaneously (702.26a). An Aura, Equipment or Fortification attached to
//! a permanent that phases out phases out with it, indirectly (702.26g), and so
//! does what is attached to that, at any depth and in any number ([`Attached`]).
//! Each gets the `phased_indirect` fact (`gx_state::facts`, D-ARCH1; 702.26g), and
//! an attachment whose bit is set phases in only with its host, never by
//! itself. One that phased out on its own is not marked and phases in at its
//! own controller's untap step (702.26a). What phased out under a player who has left
//! phases in at the first untap step after that player's next turn would have begun
//! ([`leaver_turn_passed`]; 702.26n). A permanent phased out "until" an
//! event waits for that event, not the untap step or its host phasing in
//! (610.4a). The phasing event changes no zone and no control (702.26d), so
//! nothing here is a zone change.
//!
//! Cost: one walk over the battlefield, one `chars` pull and a staged event
//! per object that phases; a game with no phasing permanent stages nothing.

use super::step::{propose, stage};
use super::{Ctx, GameStore, StepError, choose};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

mod attached;
pub(crate) use attached::Attached;

/// What the walk reads of one battlefield slot.
struct Seen {
    slot: u16,
    status: u16,
    base: u8,
    /// The `phased_indirect` fact: the object phased out because its host did
    /// (702.26g), so it waits for the host rather than its own untap step.
    indirect: bool,
    /// The `phase_in_after_leaver` fact ([`leaver_turn_passed`]; CR 702.26n).
    after_leaver: bool,
}

/// Whether slot `si` phased out indirectly, with its host (CR 702.26g): one
/// load of the facts word (`gx_state::facts`, D-ARCH1).
pub(crate) fn phased_indirect<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> bool {
    g.regions()
        .facts
        .get(si)
        .is_some_and(|w| facts::get(*w, facts::PHASED_INDIRECT) != 0)
}

/// Stages `Designate` (`on`) or `Undesignate` of the `phased_indirect` fact on
/// the object in `slot`, unless the bit already holds that value (D-ARCH1: the
/// facts word is written by `Designate` and nothing else).
fn put_indirect<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: &mut usize,
    slot: u16,
    on: bool,
) -> Result<(), StepError> {
    if phased_indirect(cx.g, usize::from(slot)) == on {
        return Ok(());
    }
    let obj = {
        let r = cx.g.regions();
        let Some(s) = r.slots.get(usize::from(slot)) else {
            return Ok(());
        };
        ObjRef {
            slot,
            incarnation: s.incarnation,
        }
        .to_u32()
    };
    let kind = if on { K::Designate } else { K::Undesignate };
    let ev = Event::new(kind, 0)
        .with_a(obj)
        .with_c(u32::from(facts::id::PHASED_INDIRECT));
    // Its host may phase out by itself and with what that is attached to: one row is enough.
    if cx.env.staged.iter().take(*n).any(|e| *e == ev) {
        return Ok(());
    }
    stage(cx, *n, ev)?;
    *n += 1;
    Ok(())
}

/// CR 723.3c: stages the copy of the prepare spell of the prepared permanent in
/// `slot` that phases in with this batch, when it has none; `floor` is the first
/// slot the batch may still create in.
fn remake_copy<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: &mut usize,
    slot: u16,
    floor: &mut usize,
) -> Result<(), StepError> {
    // CR 723.2b: the card of the copiable values (the chars view is pulled).
    let copied = chars::get(&cx.d.view(), usize::from(slot))
        .map(|e| gx_view::ce::part::copy_val::card(e.copy));
    let Some((made, rows)) =
        crate::exec::remake_prepared_copy(cx.g, usize::from(slot), *floor, copied)
    else {
        return Ok(());
    };
    for ev in rows {
        stage(cx, *n, ev)?;
        *n += 1;
    }
    *floor = made + 1;
    Ok(())
}

/// The slot at entry `i` of the battlefield `bf`.
fn seen<G: EmitStore>(g: &mut G, bf: u8, i: usize) -> Option<Seen> {
    let r = g.regions();
    let slot = *zone::segment(r.order, r.zones, r.index, bf).get(i)?;
    let s = r.slots.get(slot as usize)?;
    let w = r.facts.get(usize::from(slot)).copied().unwrap_or(0);
    Some(Seen {
        slot,
        status: s.status,
        base: s.controller(),
        indirect: facts::get(w, facts::PHASED_INDIRECT) != 0,
        after_leaver: facts::get(w, facts::PHASE_IN_AFTER_LEAVER) != 0,
    })
}

/// Stages `kind` for the object in `slot` unless the batch already has it.
fn put<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: &mut usize,
    kind: K,
    slot: u16,
) -> Result<(), StepError> {
    let (obj, dup) = {
        let r = cx.g.regions();
        let o = ObjRef {
            slot,
            incarnation: r.slots.get(usize::from(slot)).map_or(0, |s| s.incarnation),
        };
        let dup = cx
            .env
            .staged
            .get(..*n)
            .is_some_and(|rows| rows.iter().any(|e| e.a == o.to_u32()));
        (o, dup)
    };
    if !dup {
        stage(cx, *n, Event::new(kind, 0).with_a(obj.to_u32()))?;
        *n += 1;
    }
    Ok(())
}

/// Engine point (CR 702.26g): wrong, the Auras, Equipment and Fortifications
/// attached to a permanent that phases out stay phased in. Debug builds only.
#[cold]
pub(crate) fn attachments_stay_point() -> bool {
    gx_state::mutant::on("attachments-stay-phased-in")
}

/// Whether an indirectly phased-out permanent waits for its host (CR
/// 702.26h). Engine point: wrong, it phases in at its own controller's untap
/// step. Debug builds only.
#[inline]
fn waits(indirect: bool) -> bool {
    indirect && !gx_state::mutant::on("indirect-phases-in-alone")
}

/// Whether the untap step of seat `a` is the one the phased-out permanent `s` returns in
/// (CR 702.26a, 702.26n). Engine point: wrong, any player's is. Debug builds only.
#[inline]
fn returns_for(a: u8, s: &Seen) -> bool {
    s.base == a || s.after_leaver || gx_state::mutant::on("phases-in-at-any-untap-step")
}

/// Stages the phase-out of what is attached to `host`, which phases out, at any depth: each
/// phases out indirectly (CR 702.26g, 702.26h). One that is out already keeps the way it went
/// out, and so does what is attached to it.
fn attachments_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: &mut usize,
    host: u16,
) -> Result<(), StepError> {
    if attachments_stay_point() {
        return Ok(());
    }
    let mut walk = Attached::to(usize::from(host), true);
    while let Some(x) = walk.next(cx.g.regions().slots) {
        let out = |s: &Slot| s.status & status::PHASED_OUT != 0;
        if cx.g.regions().slots.get(x).is_none_or(out) {
            continue;
        }
        walk.enter();
        let x = x as u16;
        put(cx, n, K::PhaseOut, x)?;
        put_indirect(cx, n, x, true)?;
        put_unattach(cx, n, x, true)?;
    }
    Ok(())
}

/// Engine points (CR 702.26i, 702.26j): wrong, an attached permanent that
/// phases in comes back unattached, or one that phases out is unattached as
/// it goes. The `Unattach` row for the object in `si`, if a point is on and
/// it is attached. Debug builds only.
#[cold]
pub(crate) fn unattach_point<G: EmitStore + ?Sized>(
    g: &mut G,
    si: usize,
    out: bool,
) -> Option<Event> {
    let on = if out {
        gx_state::mutant::on("phasing-emits-unattach")
    } else {
        gx_state::mutant::on("phased-in-unattached")
    };
    if !on {
        return None;
    }
    let s = g.regions().slots.get(si)?;
    let obj = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    };
    (s.attached != ObjRef::NONE.to_u32()).then(|| Event::new(K::Unattach, 0).with_a(obj.to_u32()))
}

/// Stages [`unattach_point`]'s row for `slot`, if any.
#[inline(always)]
fn put_unattach<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: &mut usize,
    slot: u16,
    out: bool,
) -> Result<(), StepError> {
    if let Some(ev) = unattach_point(cx.g, usize::from(slot), out) {
        stage(cx, *n, ev)?;
        *n += 1;
    }
    Ok(())
}

/// Stages what phases in with the phased-out permanent `s` in the untap step of seat `a`:
/// nothing when it waits for something else, else itself and what waits for it.
fn come_in<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: &mut usize,
    (a, s): (u8, &Seen),
    floor: &mut usize,
) -> Result<(), StepError> {
    // 702.26a: it phased out under this seat's control (the store
    // controller is unchanged while it is out, 702.26d; `follow`);
    // 702.26n: or under that of a seat that has left, whose next turn
    // would have begun; 702.26g: an indirectly phased-out permanent
    // waits for its host; 610.4a: one phased out "until" an event
    // waits for that event, not untap.
    if !returns_for(a, s) || waits(s.indirect) || phased_until(cx.g, s.slot) {
        return Ok(());
    }
    // CR 101.2, 614.17: it can't phase in now, and neither does what waits for it (702.26g).
    let inc = (cx.g.regions().slots.get(usize::from(s.slot))).map_or(0, |x| x.incarnation);
    let come = ObjRef {
        slot: s.slot,
        incarnation: inc,
    };
    let come = Event::new(K::PhaseIn, 0).with_a(come.to_u32());
    if super::activate::costs::forbidden(cx, &come)? {
        return Ok(());
    }
    put(cx, n, K::PhaseIn, s.slot)?;
    put_unattach(cx, n, s.slot, false)?;
    put_indirect(cx, n, s.slot, false)?;
    if s.after_leaver {
        let ev = after_leaver(cx.g, s.slot, false);
        stage(cx, *n, ev)?;
        *n += 1;
    }
    // CR 723.3c: a prepared permanent has its copy again as it phases in.
    remake_copy(cx, n, s.slot, floor)?;
    // 702.26g: with what phased out with it, at any depth.
    let mut walk = Attached::to(usize::from(s.slot), false);
    while let Some(x) = walk.next(cx.g.regions().slots) {
        let slot = x as u16;
        if phased_indirect(cx.g, x) && !phased_until(cx.g, slot) {
            walk.enter();
            put(cx, n, K::PhaseIn, slot)?;
            put_indirect(cx, n, slot, false)?;
        }
    }
    Ok(())
}

/// CR 502.1: the active seat's permanents phase out and in, as one batch.
pub(super) fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let a = super::step::active(cx.g);
    if !choose::has(cx.live_mask(), a) {
        return Ok(());
    }
    let bf = zone::battlefield(cx.layout_seats());
    cx.pull(ViewId::Chars)?;
    let mut n = 0;
    let mut i = 0;
    let mut floor = 0;
    let mut out = false;
    while let Some(s) = seen(cx.g, bf, i) {
        i += 1;
        if s.status & status::PHASED_OUT != 0 {
            // CR 302.6, 702.26d: what is out and back with this seat is theirs since the turn began.
            if !out {
                out = true;
                super::follow::while_out::turn_began(cx, a)?;
            }
            come_in(cx, &mut n, (a, &s), &mut floor)?;
        } else {
            let phasing = chars::get(&cx.d.view(), usize::from(s.slot))
                .is_some_and(|e| e.controller() == a && chars::has(&e, chars::kw::PHASING));
            if !phasing {
                continue;
            }
            put(cx, &mut n, K::PhaseOut, s.slot)?;
            put_unattach(cx, &mut n, s.slot, true)?;
            attachments_out(cx, &mut n, s.slot)?;
        }
    }
    propose(cx, 0, n)?;
    Ok(())
}

/// The row an effect that phases `si` in clears the `phase_in_after_leaver` fact with, if
/// it is set: the wait is over (CR 702.26n), and the next phase-out is a new one.
pub(crate) fn leaver_wait_over<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> Option<Event> {
    let w = g.regions().facts.get(si).copied()?;
    // Engine point (CR 702.26n): wrong, a later phase-out does not wait at all.
    if gx_state::mutant::on("leaver-wait-never-ends") {
        return None;
    }
    (facts::get(w, facts::PHASE_IN_AFTER_LEAVER) != 0).then(|| after_leaver(g, si as u16, false))
}

/// The row that sets (`on`) or clears the `phase_in_after_leaver` fact of `slot`.
fn after_leaver<G: EmitStore + ?Sized>(g: &mut G, slot: u16, on: bool) -> Event {
    let obj = ObjRef {
        slot,
        incarnation: (g.regions().slots.get(usize::from(slot))).map_or(0, |s| s.incarnation),
    };
    let kind = if on { K::Designate } else { K::Undesignate };
    Event::new(kind, 0)
        .with_a(obj.to_u32())
        .with_c(u32::from(facts::id::PHASE_IN_AFTER_LEAVER))
}

/// CR 702.26n: the next turn of `seat`, which has left, would have begun. What phased
/// out under its control phases in during the next untap step, whoever's it is; what
/// phased out with its host waits for the host (CR 702.26g). `true` when a batch waits in a
/// `Replace` frame.
///
/// Cost: one walk over the battlefield, only where a departed seat's turn is passed over.
pub(crate) fn leaver_turn_passed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    // Engine point (CR 702.26n): wrong, it waits for ever, or for its owner.
    if gx_state::mutant::on("leaver-phased-out-waits") {
        return Ok(false);
    }
    let bf = zone::battlefield(cx.layout_seats());
    let (mut i, mut batch) = (0, None);
    while let Some(s) = seen(cx.g, bf, i) {
        i += 1;
        if s.status & status::PHASED_OUT == 0 || s.base != seat || s.after_leaver || s.indirect {
            continue;
        }
        let b = match batch {
            Some(b) => b,
            None => *batch.insert(cx.batch()?),
        };
        let mut ev = after_leaver(cx.g, s.slot, true);
        ev.batch = b;
        cx.emit_with(&ev, &[])?;
    }
    // Its controller gets it before the next turn begins, so it is that player's since then
    // (CR 302.6).
    Ok(batch.is_some() && super::follow::sync(cx)?)
}

/// Whether `obj` is a permanent that is phased out.
pub(crate) fn is_out<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> bool {
    let r = g.regions();
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(obj)).filter(|_| obj != 0);
    si.and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| s.zone == zone::battlefield(r.n) && s.status & status::PHASED_OUT != 0)
}

/// Whether a live "until" phase-out delayed record names `slot`'s object or holds it
/// (CR 610.4a: it waits for its own event, not untap or a host phasing in).
pub(crate) fn phased_until<G: EmitStore + ?Sized>(g: &mut G, slot: u16) -> bool {
    let inc = (g.regions().slots.get(usize::from(slot))).map(|s| s.incarnation);
    let obj = |incarnation| ObjRef { slot, incarnation }.to_u32();
    inc.is_some_and(|inc| phase_until_row(g, obj(inc), 0).is_some())
}

/// The row that ends what makes the phased-out `obj` wait for an event, from entry `from` on, and the
/// entry after it: the `DelayedEnd` of a live "until" record that names it, or the `LinkClear` of its
/// place in the set of one that holds it (CR 610.4a). `None` at once when no delayed record is in use.
///
/// Cost: one walk of the delayed records and, where one keeps something out, of the links.
pub(crate) fn phase_until_row<G: EmitStore + ?Sized>(
    g: &mut G,
    obj: u32,
    from: usize,
) -> Option<(Event, usize)> {
    use crate::trigger::link::{HELD_ID, PHASE_UNTIL};
    let r = g.regions();
    if super::step::none_used(r.delayed_free, r.delayed.len()) {
        return None;
    }
    let keeps = |i: usize| {
        let used = (r.delayed_free.get(i / 32)).is_some_and(|w| w & (1 << (i % 32)) == 0);
        (r.delayed.get(i)).filter(|d| used && d.flags & PHASE_UNTIL != 0)
    };
    let n = r.delayed.len();
    if let Some(i) = (from..n).find(|&i| keeps(i).is_some_and(|d| d.named == obj)) {
        return Some((Event::new(K::DelayedEnd, 0).with_c(i as u32), i + 1));
    }
    // Engine point (CR 610.4a): wrong, only a permanent that phased out alone waits.
    if gx_state::mutant::on("phased-out-set-does-not-wait")
        || !(0..n).any(|i| keeps(i).is_some())
        || super::step::none_used(r.links_free, r.links.len())
    {
        return None;
    }
    let held = |i: &usize| {
        r.links.get(*i).is_some_and(|l| {
            l.link == HELD_ID && l.owner == obj && keeps(usize::from(l.value)).is_some()
        })
    };
    let i = crate::marks::used_rows(r.links_free, r.links.len())
        .filter(|&i| n + i >= from)
        .find(held)?;
    Some((Event::new(K::LinkClear, 0).with_c(i as u32), n + i + 1))
}
