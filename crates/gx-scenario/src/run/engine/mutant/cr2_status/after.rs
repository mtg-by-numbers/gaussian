//! After-action slot edits for `mutant::cr2_status` (phasing, monstrous and
//! designation wrong engines), split out of the group file.

use super::super::super::{Game, Layout};
use super::super::Before;
use super::{Held, M};
use crate::run::Refusal;
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::zone::status;
use std::any::Any;

/// The monstrous flag of a permanent survives a zone change, so the object
/// that comes back is monstrous too (CR 701.37b broken): for every slot that
/// was monstrous before the action and holds a new object now, the bit is put
/// back in the new incarnation's facts word.
pub(super) fn monstrous_after<G: Layout>(g: &mut Game<G>, b: &Before, saved: Option<&dyn Any>) {
    let Some(held) = saved.and_then(|s| s.downcast_ref::<Held>()) else {
        return;
    };
    let mut marked = Vec::new();
    {
        let r = g.g.regions();
        for &i in &held.monstrous {
            let (Some(now), Some(was)) = (r.slots.get(i), b.slots.get(i)) else {
                continue;
            };
            if now.incarnation == was.incarnation {
                continue;
            }
            if let Some(w) = r.facts.get_mut(i) {
                *w = gx_state::facts::put(*w, gx_state::facts::MONSTROUS, 1);
                marked.push(i);
            }
        }
    }
    for i in marked {
        g.touched(Some(i), None, gx_state::event::facet::DESIGNATION);
    }
}

/// Marks slot `i` phased out indirectly whenever its host is phased out: the
/// old reading of CR 702.26g, where the attachment's own phase-out never
/// mattered (`PhasingIndirectByHostStatus`).
fn mark_indirect_by_host(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    facts: &mut [u64],
    i: usize,
) {
    let host_out = slots.get(i).is_some_and(|s| {
        gx_state::store::resolve(slots, ObjRef::from_u32(s.attached))
            .and_then(|h| slots.get(usize::from(h)))
            .is_some_and(|h| h.status & status::PHASED_OUT != 0)
    });
    if host_out
        && let Some(w) = facts.get_mut(i)
    {
        *w = gx_state::facts::put(*w, gx_state::facts::PHASED_INDIRECT, 1);
    }
}

/// Phasing and untap-step-order slot mutations applied after an action.
pub(super) fn phasing_after<G: Layout>(g: &mut Game<G>, m: M, b: &Before) -> Result<(), Refusal> {
    let bf_slots = b.slots.len();
    let mut drawn = Vec::new();
    let mut unattach = Vec::new();
    {
        let r = g.g.regions();
        for i in 0..bf_slots.min(r.slots.len()) {
            let old = b.slots[i].status;
            let new = r.slots[i].status;
            let out_now = new & status::PHASED_OUT != 0;
            let out_was = old & status::PHASED_OUT != 0;
            match m {
                M::PhasedOutStaysIn => r.slots[i].status = new & !status::PHASED_OUT,
                M::UntapBeforePhaseIn
                    if b.decided
                        && out_was
                        && !out_now
                        && old & status::TAPPED != 0
                        && new & status::TAPPED == 0 =>
                {
                    r.slots[i].status = new | status::TAPPED;
                }
                M::PhasingPerInstance if b.decided && out_now && !out_was => {
                    r.slots[i].status = new & !status::PHASED_OUT;
                }
                M::PhasedInNever if out_was && !out_now => {
                    r.slots[i].status = new | status::PHASED_OUT;
                }
                M::PhaseInIsAnEntry if out_was && !out_now => drawn.push(r.slots[i].controller()),
                M::AttachmentStaysIn if out_now && !out_was => {
                    let host =
                        gx_state::store::resolve(r.slots, ObjRef::from_u32(r.slots[i].attached));
                    if host
                        .is_some_and(|h| r.slots[usize::from(h)].status & status::PHASED_OUT != 0)
                    {
                        r.slots[i].status = new & !status::PHASED_OUT;
                    }
                }
                M::IndirectIsDirect if b.decided && out_now && out_was => {
                    let host =
                        gx_state::store::resolve(r.slots, ObjRef::from_u32(r.slots[i].attached));
                    let mine = r.slots[i].controller() == r.turn_plan.active;
                    if mine
                        && host.is_some_and(|h| {
                            r.slots[usize::from(h)].status & status::PHASED_OUT != 0
                        })
                    {
                        r.slots[i].status = new & !status::PHASED_OUT;
                    }
                }
                M::PhasedInUnattached if out_was && !out_now => {
                    r.slots[i].attached = ObjRef::NONE.to_u32();
                }
                // The old reading: indirect whenever the host is phased out.
                M::PhasingIndirectByHostStatus => mark_indirect_by_host(r.slots, r.facts, i),
                M::PhasingEmitsUnattach
                    if out_now && !out_was && r.slots[i].attached != ObjRef::NONE.to_u32() =>
                {
                    unattach.push(
                        ObjRef {
                            slot: i as u16,
                            incarnation: r.slots[i].incarnation,
                        }
                        .to_u32(),
                    );
                }
                _ => {}
            }
        }
    }
    for seat in drawn {
        g.emit(Event::draw(0, seat, 0))?;
    }
    for obj in unattach {
        g.emit(Event::new(EventKind::Unattach, 0).with_a(obj))?;
    }
    Ok(())
}

/// The designation mutants: `held` is what each seat had before the action.
pub(super) fn designations<G: Layout>(g: &mut Game<G>, m: M, bit: u8, held: &Held) {
    let mask = 1u8 << bit;
    let r = g.g.regions();
    let bf = gx_state::zone::battlefield(r.n);
    match m {
        // The designation never changes hands.
        M::MonarchNeverSet | M::InitiativeNeverSet => {
            for (s, was) in r.seats.iter_mut().zip(&held.seats) {
                s.designations = s.designations & !mask | was & mask;
            }
        }
        // A seat that held it keeps it.
        M::TwoMonarchs | M::TwoInitiatives => {
            for (s, was) in r.seats.iter_mut().zip(&held.seats) {
                s.designations |= was & mask;
            }
        }
        // Nine permanents are enough.
        M::AscendAtNine => {
            for (i, s) in r.seats.iter_mut().enumerate() {
                let owned = r
                    .slots
                    .iter()
                    .filter(|x| x.zone == bf && usize::from(x.controller()) == i)
                    .count();
                if owned >= 9 {
                    s.designations |= mask;
                }
            }
        }
        // Nine permanents with an Ascend permanent are enough (CR 702.131b broken).
        M::AscendStaticAtNine => {
            for (i, s) in r.seats.iter_mut().enumerate() {
                let mut owned = 0usize;
                let mut has_ascend = false;
                for x in r.slots.iter() {
                    if x.zone != bf
                        || x.status & status::PHASED_OUT != 0
                        || usize::from(x.controller()) != i
                    {
                        continue;
                    }
                    owned += 1;
                    if x.status & status::FACE_DOWN == 0 && g.prog.is_ascend_card(x.card) {
                        has_ascend = true;
                    }
                }
                if has_ascend && owned >= 9 {
                    s.designations |= mask;
                }
            }
        }
        // Dropping below ten permanents removes the city's blessing (CR 702.131c broken).
        M::AscendBlessingDropsAtNine => {
            for (i, s) in r.seats.iter_mut().enumerate() {
                let owned = r
                    .slots
                    .iter()
                    .filter(|x| {
                        x.zone == bf
                            && x.status & status::PHASED_OUT == 0
                            && usize::from(x.controller()) == i
                    })
                    .count();
                if owned < 10 {
                    s.designations &= !mask;
                }
            }
        }
        // Past the first holder, nobody else keeps it.
        M::BlessingOneSeat => {
            let first = r.seats.iter().position(|s| s.designations & mask != 0);
            for (i, s) in r.seats.iter_mut().enumerate() {
                if Some(i) != first {
                    s.designations &= !mask;
                }
            }
        }
        _ => {}
    }
}
