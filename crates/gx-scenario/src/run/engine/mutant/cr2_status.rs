//! `gx-scenario::run::engine::mutant::cr2_status`: the wrong engines of the
//! wave-2 `status` lane: phasing (CR 502.1, 702.26) and the seat
//! designations (CR 726, 727, 702.131). Each edits the store after an
//! action, outside `emit` (a fixture, never a game), and only while one of
//! this group's mutations is active.

use super::super::{Game, Layout};
use super::Before;
use crate::run::Refusal;
use gx_core::control::combat::require::{RING_LEVEL_LINK, is_ring_bearer, is_suspect};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind, designation};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use std::any::Any;

group! {
    Cr2Status;
    /// A phased-out permanent is read as phased in: the status never stays
    /// (CR 702.26b).
    PhasedOutStaysIn,
    /// A permanent that phased in is phased out again: it never comes back
    /// (CR 702.26c).
    PhasedInNever,
    /// A decision (the untap step's phasing) leaves the permanent phased
    /// in, as if each phasing instance toggled it: out, then in (CR 702.26p).
    PhasingPerInstance,
    /// Phasing in draws the controller a card, as an enters trigger would
    /// (CR 702.26d).
    PhaseInIsAnEntry,
    /// An Equipment that phased out with its host phases in again at once
    /// (CR 702.26g).
    AttachmentStaysIn,
    /// An Equipment that phased out indirectly phases in on its own
    /// controller's untap step, not with its host (CR 702.26h).
    IndirectIsDirect,
    /// A phased-out permanent stays in the game when its owner leaves it
    /// (CR 702.26k).
    PhasedOutStaysOnLeaving,
    /// An Equipment that phased in comes back unattached (CR 702.26i).
    PhasedInUnattached,
    /// Taking the monarch designation changes nothing (CR 726.1).
    MonarchNeverSet,
    /// The old monarch keeps the designation as another takes it (CR 726.3).
    TwoMonarchs,
    /// Taking the initiative changes nothing (CR 727.1).
    InitiativeNeverSet,
    /// The old holder keeps the initiative as another takes it (CR 727.3).
    TwoInitiatives,
    /// A seat with nine permanents has the city's blessing too (CR 702.131a).
    AscendAtNine,
    /// Only the first seat to get the city's blessing keeps it (CR 702.131c).
    BlessingOneSeat,
    /// The monarch's inherent triggers never fire: no end-step draw and no
    /// combat-damage steal (CR 726.2).
    MonarchNoEndDraw,
    /// A leaving monarch's crown leaves with it (CR 726.4).
    MonarchNotHandedOver,
    /// A leaving monarch's crown goes to the seat after the leaver, left or
    /// not, not to the active seat or the next that stays (CR 726.4).
    MonarchToNextSeat,
    /// The initiative's combat-damage trigger never fires (CR 727.2).
    InitiativeNoCombatSteal,
    /// A leaving initiative holder's initiative leaves with it (CR 727.4).
    InitiativeNotHandedOver,
    /// Taking the initiative again emits no event (CR 727.5).
    InitiativeRepeatSilent,
    /// Suspecting wears off at cleanup instead of lasting until the permanent
    /// leaves or is unsuspected (CR 701.60, 701.60a).
    SuspectEndsAtEot,
    /// Unsuspecting a suspected permanent does nothing (CR 701.60a).
    UnsuspectIgnored,
    /// Suspected is treated as a copiable value when a copy enters (CR 701.60b).
    SuspectCopied,
    /// A suspected permanent does not gain menace (CR 701.60c).
    SuspectNoMenace,
    /// A suspected permanent can still block (CR 701.60c).
    SuspectCanBlock,
    /// Suspecting an already-suspected permanent reapplies it with a fresh
    /// timestamp (CR 701.60d).
    RepeatSuspectReapplies,
    /// Choosing a new Ring-bearer keeps the old Ring-bearer designated too
    /// (CR 701.54, 701.54a).
    RingKeepsOldBearer,
    /// Ring-bearer is copied onto a newly created copy of the bearer
    /// (CR 701.54b).
    RingBearerCopied,
    /// The Ring's first ability does not make the Ring-bearer legendary
    /// (CR 701.54c).
    RingNoLegendary,
    /// The Ring's tempt count stays stuck at 1, never unlocking levels 2-4
    /// (CR 701.54c).
    RingStuckAtOne,
    /// "Whenever the Ring tempts you" fails to trigger when no creature was
    /// chosen as Ring-bearer (CR 701.54d).
    RingTemptNeedsCreature,
    /// An "if this creature is your Ring-bearer" condition is ignored
    /// (CR 701.54e).
    RingBearerCondIgnored,
    /// A monarch-gated static ability applies even when no seat is the monarch
    /// (CR 726.5).
    MonarchStaticIgnored,
    /// A continuous effect on a phased-out permanent does not expire while it
    /// is phased out (CR 702.26f).
    PhasedOutEffectsWait,
    /// Untapping runs before phasing in during the untap step, so a tapped
    /// phased-out permanent phases in still tapped (CR 703.4a).
    UntapBeforePhaseIn,
    /// Phasing out a permanent with attachments emits `Unattach` for each
    /// attachment that phased out (CR 702.26j).
    PhasingEmitsUnattach,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (
        M::PhasedOutStaysIn,
        &[
            "502.1", "702.26", "702.26a", "702.26b", "702.26d", "702.26e", "702.26g", "702.26i",
            "702.26p",
        ],
    ),
    (M::PhasedInNever, &["702.26c"]),
    (M::PhasingPerInstance, &["702.26p"]),
    (M::PhaseInIsAnEntry, &["702.26d"]),
    (M::PhasedOutEffectsWait, &["702.26f"]),
    (M::AttachmentStaysIn, &["702.26g"]),
    (M::IndirectIsDirect, &["702.26h"]),
    (M::PhasedOutStaysOnLeaving, &["702.26k"]),
    (M::PhasedInUnattached, &["702.26i"]),
    (M::PhasingEmitsUnattach, &["702.26j"]),
    (M::MonarchNeverSet, &["726.1"]),
    (M::TwoMonarchs, &["726.3"]),
    (M::InitiativeNeverSet, &["727.1"]),
    (M::TwoInitiatives, &["727.3"]),
    (M::AscendAtNine, &["702.131", "702.131a"]),
    (M::BlessingOneSeat, &["702.131c"]),
    (M::MonarchNoEndDraw, &["726.2"]),
    (M::MonarchNotHandedOver, &["726.4"]),
    (M::MonarchToNextSeat, &["726.4"]),
    (M::InitiativeNoCombatSteal, &["727.2"]),
    (M::InitiativeNotHandedOver, &["727.4"]),
    (M::InitiativeRepeatSilent, &["727.5"]),
    (M::SuspectEndsAtEot, &["701.60", "701.60a"]),
    (M::UnsuspectIgnored, &["701.60a"]),
    (M::SuspectCopied, &["701.60b"]),
    (M::SuspectNoMenace, &["701.60c"]),
    (M::SuspectCanBlock, &["701.60c"]),
    (M::RepeatSuspectReapplies, &["701.60d"]),
    (M::RingKeepsOldBearer, &["701.54", "701.54a"]),
    (M::RingBearerCopied, &["701.54b"]),
    (M::RingNoLegendary, &["701.54c"]),
    (M::RingStuckAtOne, &["701.54c"]),
    (M::RingTemptNeedsCreature, &["701.54d"]),
    (M::RingBearerCondIgnored, &["701.54e"]),
    (M::MonarchStaticIgnored, &["726.5"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::UntapBeforePhaseIn,
    &["703.4a"],
    &["a-permanent-phases-in-and-untaps-in-the-same-step"],
)];

/// Saved state from `before`: seat designations, any repeat-suspect spell on
/// the stack, any live Ring-bearer records, and any CE records on phased-out
/// permanents before the action.
struct Held {
    seats: Vec<u8>,
    repeat_suspect: Option<(u32, usize, CeRecord)>,
    ring_bearers: Vec<CeRecord>,
    phased_out_ce: Vec<CeRecord>,
}

/// The designation bit hidden during an action to suppress inherent triggers.
fn hidden_mask(m: M) -> Option<u8> {
    match m {
        M::MonarchNoEndDraw => Some(1 << designation::MONARCH),
        M::InitiativeNoCombatSteal => Some(1 << designation::INITIATIVE),
        _ => None,
    }
}

/// The designation bit a variant is about.
fn bit_of(m: M) -> Option<u8> {
    Some(match m {
        M::MonarchNeverSet | M::TwoMonarchs => designation::MONARCH,
        M::InitiativeNeverSet | M::TwoInitiatives => designation::INITIATIVE,
        M::BlessingOneSeat | M::AscendAtNine => designation::CITYS_BLESSING,
        _ => return None,
    })
}

impl super::hooks::Hooks for M {
    fn op<G: Layout>(self, g: &mut Game<G>, code: gx_prog::op::Opcode, regs: &[u32; 8]) -> Option<u32> {
        let holds = |g: &mut Game<G>| {
            let r = g.g.regions();
            r.seats
                .get(regs[0] as usize)
                .is_some_and(|s| s.designations & (1 << designation::INITIATIVE) != 0)
        };
        (self == M::InitiativeRepeatSilent
            && code == gx_prog::op::Opcode::Designate
            && holds(g))
        .then_some(1)
    }

    fn concede<G: Layout>(self, g: &mut Game<G>, seat: u8) -> Option<u32> {
        let bit = match self {
            M::MonarchNotHandedOver | M::MonarchToNextSeat => designation::MONARCH,
            M::InitiativeNotHandedOver => designation::INITIATIVE,
            M::PhasedOutStaysOnLeaving => {
                // The seat leaves, then what it had phased out is put back.
                let slots = g.g.regions().slots.to_vec();
                g.leave_seats(1 << seat).ok()?;
                revive(g, &slots).ok()?;
                return Some(1);
            }
            _ => return None,
        };
        // The holder's designation is dropped before it leaves, so nothing
        // is handed over; the next-seat variant then gives it to the seat
        // after the leaver.
        let (n, held) = {
            let r = g.g.regions();
            let s = r.seats.get_mut(usize::from(seat))?;
            let held = s.designations & (1 << bit) != 0;
            s.designations &= !(1 << bit);
            (r.n, held)
        };
        g.leave_seats(1 << seat).ok()?;
        if held && self == M::MonarchToNextSeat {
            // The seat after the leaver, left or not.
            let next = (usize::from(seat) + 1) % n;
            g.emit(Event::new(gx_state::event::EventKind::Designate, 0)
                .with_seat(next as u8)
                .with_c(u32::from(bit)))
                .ok()?;
        }
        Some(1)
    }

    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        _code: Option<gx_prog::op::Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        let repeat_suspect = if self == M::RepeatSuspectReapplies {
            pending_repeat_suspect(g)
        } else {
            None
        };
        let ring_bearers = if self == M::RingKeepsOldBearer {
            live_ring_bearers(g)
        } else {
            Vec::new()
        };
        let phased_out_ce = if self == M::PhasedOutEffectsWait {
            live_phased_out_ce(g)
        } else {
            Vec::new()
        };
        let r = g.g.regions();
        let seats = r.seats.iter().map(|s| s.designations).collect();
        // Suppress inherent triggers: hide the designation while the action runs.
        if let Some(mask) = hidden_mask(self) {
            r.seats.iter_mut().for_each(|s| s.designations &= !mask);
        }
        Some(Box::new(Held {
            seats,
            repeat_suspect,
            ring_bearers,
            phased_out_ce,
        }))
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if let Some(mask) = hidden_mask(self) {
            let held = saved.and_then(|s| s.downcast_ref::<Held>());
            let r = g.g.regions();
            for (s, was) in r.seats.iter_mut().zip(held.map_or(&[][..], |h| &h.seats)) {
                s.designations |= was & mask;
            }
            return Ok(());
        }
        if let Some(bit) = bit_of(self) {
            let Some(held) = saved.and_then(|s| s.downcast_ref::<Held>()) else {
                return Ok(());
            };
            designations(g, self, bit, held);
            return Ok(());
        }
        if self == M::SuspectCopied {
            return copy_ce(g, b, is_suspect);
        }
        if self == M::RingBearerCopied {
            return copy_ce(g, b, is_ring_bearer);
        }
        if self == M::RingKeepsOldBearer {
            if let Some(held) = saved.and_then(|s| s.downcast_ref::<Held>()) {
                restore_old_ring_bearers(g, &held.ring_bearers)?;
            }
            return Ok(());
        }
        if self == M::PhasedOutEffectsWait {
            if let Some(held) = saved.and_then(|s| s.downcast_ref::<Held>()) {
                restore_phased_out_ce(g, &held.phased_out_ce)?;
            }
            return Ok(());
        }
        if self == M::RingStuckAtOne {
            clamp_ring_level(g)?;
            return Ok(());
        }
        if self == M::RepeatSuspectReapplies {
            if let Some((spell, k, rec)) = saved
                .and_then(|s| s.downcast_ref::<Held>())
                .and_then(|h| h.repeat_suspect)
            {
                reapply_suspect(g, spell, k, rec)?;
            }
            return Ok(());
        }
        phasing_after(g, self, b)
    }
}

/// Phasing and untap-step-order slot mutations applied after an action.
fn phasing_after<G: Layout>(g: &mut Game<G>, m: M, b: &Before) -> Result<(), Refusal> {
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
fn designations<G: Layout>(g: &mut Game<G>, m: M, bit: u8, held: &Held) {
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

/// Puts back, as a fresh object, each phased-out permanent the action
/// removed from the game.
fn revive<G: Layout>(g: &mut Game<G>, was: &[Slot]) -> Result<(), Refusal> {
    let bf = gx_state::zone::battlefield(g.g.regions().n);
    for (i, old) in was.iter().enumerate() {
        let gone = {
            let r = g.g.regions();
            old.zone == bf
                && old.status & status::PHASED_OUT != 0
                && gx_state::zone::bit(r.free, i)
        };
        if gone {
            let to = gx_state::zone::pack_dest(bf, gx_state::zone::Pos::Bottom);
            let ev = Event::zone_move(0, i as u32, to, gx_state::zone::Cause::Create)
                .with_b(u32::from(old.card) | u32::from(old.owner()) << 24);
            g.emit(ev)?;
        }
    }
    Ok(())
}

/// Copies a live suspect or Ring-bearer record onto any newly created
/// battlefield token with the same card id (CR 701.60b, 701.54b broken).
fn copy_ce<G: Layout>(
    g: &mut Game<G>,
    b: &Before,
    pred: fn(&gx_view::ce::part::Part) -> bool,
) -> Result<(), Refusal> {
    let mut add: Vec<(u32, CeRecord)> = Vec::new();
    {
        let r = g.g.regions();
        let bf = zone::battlefield(r.n);
        let mut marked: Vec<(u16, CeRecord)> = Vec::new();
        for (k, rec) in r.ce.iter().enumerate() {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if free
                || !g
                    .prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| pred(&p))
            {
                continue;
            }
            if let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(rec.scope))
                && let Some(s) = r.slots.get(usize::from(si))
                && s.zone == bf
            {
                marked.push((s.card, *rec));
            }
        }
        for (i, s) in r.slots.iter().enumerate() {
            let was_bf = b
                .slots
                .get(i)
                .is_some_and(|o| o.zone == bf && o.incarnation == s.incarnation);
            if s.zone != bf || was_bf || s.status & status::TOKEN == 0 {
                continue;
            }
            if let Some((_, rec)) = marked.iter().find(|(card, _)| *card == s.card) {
                let obj = ObjRef {
                    slot: i as u16,
                    incarnation: s.incarnation,
                }
                .to_u32();
                add.push((obj, *rec));
            }
        }
    }
    for (obj, mut rec) in add {
        rec.scope = obj;
        rec.until = obj;
        emit_ce_add(g, &rec)?;
    }
    Ok(())
}

/// Every live Ring-bearer `CeRecord` currently in the store.
fn live_ring_bearers<G: Layout>(g: &mut Game<G>) -> Vec<CeRecord> {
    let r = g.g.regions();
    r.ce.iter()
        .enumerate()
        .filter_map(|(k, rec)| {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            (!free
                && g.prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| is_ring_bearer(&p)))
            .then_some(*rec)
        })
        .collect()
}

/// Re-adds any previously live Ring-bearer record that was dropped while its
/// bearer is still on the battlefield (CR 701.54a broken).
fn restore_old_ring_bearers<G: Layout>(
    g: &mut Game<G>,
    was: &[CeRecord],
) -> Result<(), Refusal> {
    let now = live_ring_bearers(g);
    let mut restore = Vec::new();
    {
        let r = g.g.regions();
        let bf = zone::battlefield(r.n);
        for rec in was {
            let still_has = now.iter().any(|x| x.scope == rec.scope);
            let on_bf = gx_state::store::resolve(r.slots, ObjRef::from_u32(rec.scope))
                .and_then(|si| r.slots.get(usize::from(si)))
                .is_some_and(|s| s.zone == bf);
            if !still_has && on_bf {
                restore.push(*rec);
            }
        }
    }
    for rec in restore {
        emit_ce_add(g, &rec)?;
    }
    Ok(())
}

/// Clamps every Ring emblem's tempt count link to 1 (CR 701.54c broken).
fn clamp_ring_level<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let mut clamp = Vec::new();
    {
        let r = g.g.regions();
        for (i, rec) in r.links.iter().enumerate() {
            let free = r
                .links_free
                .get(i / 32)
                .is_some_and(|w| w & (1 << (i % 32)) != 0);
            if !free && rec.link == RING_LEVEL_LINK && rec.value > 1 {
                clamp.push(rec.owner);
            }
        }
    }
    for owner in clamp {
        g.emit(
            Event::new(EventKind::LinkSet, 0)
                .with_a(owner)
                .with_b(u32::from(RING_LEVEL_LINK) | 1u32 << 16),
        )?;
    }
    Ok(())
}

/// If the top of the stack is a suspect spell targeting an already-suspected
/// permanent, returns `(spell_obj, ce_index, record)`.
fn pending_repeat_suspect<G: Layout>(g: &mut Game<G>) -> Option<(u32, usize, CeRecord)> {
    let r = g.g.regions();
    let stack = zone::stack(r.n);
    let &top_si = zone::segment(r.order, r.zones, r.index, stack).last()?;
    let s = r.slots.get(usize::from(top_si))?;
    if !g.prog.part(s.stack_ability, 0).is_some_and(|p| is_suspect(&p)) {
        return None;
    }
    let at = usize::from(s.targets_at & 0x7FF).checked_sub(1)?;
    let target = r.targets.get(at)?.to_u32();
    let spell = ObjRef {
        slot: top_si,
        incarnation: s.incarnation,
    }
    .to_u32();
    for (k, rec) in r.ce.iter().enumerate() {
        let free = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        if !free
            && rec.scope == target
            && g.prog
                .part(rec.routine, rec.part)
                .is_some_and(|p| is_suspect(&p))
        {
            return Some((spell, k, *rec));
        }
    }
    None
}

/// When a repeat-suspect spell resolved, replaces the target's suspect record
/// with a freshly timestamped one (CR 701.60d broken).
fn reapply_suspect<G: Layout>(
    g: &mut Game<G>,
    spell: u32,
    k: usize,
    rec: CeRecord,
) -> Result<(), Refusal> {
    let resolved = {
        let r = g.g.regions();
        let on_stack = gx_state::store::resolve(r.slots, ObjRef::from_u32(spell))
            .and_then(|si| r.slots.get(usize::from(si)))
            .is_some_and(|s| s.zone == zone::stack(r.n));
        let still_live = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) == 0);
        !on_stack && still_live
    };
    if !resolved {
        return Ok(());
    }
    g.emit(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
    emit_ce_add(g, &rec)
}

/// Emits `CeAdd` for `rec` into the first free CE record slot.
fn emit_ce_add<G: Layout>(g: &mut Game<G>, rec: &CeRecord) -> Result<(), Refusal> {
    let k = {
        let r = g.g.regions();
        (0..r.ce.len()).find(|&k| {
            r.ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0)
        })
    };
    let Some(k) = k else {
        return Ok(());
    };
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(rec, &mut words);
    g.emit_with(Event::new(EventKind::CeAdd, 0).with_c(k as u32), &words)
        .map(|_| ())
}

/// Every live single-object `CeRecord` currently affecting a phased-out
/// battlefield permanent.
fn live_phased_out_ce<G: Layout>(g: &mut Game<G>) -> Vec<CeRecord> {
    let r = g.g.regions();
    let bf = zone::battlefield(r.n);
    r.ce.iter()
        .enumerate()
        .filter_map(|(k, rec)| {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if free {
                return None;
            }
            let phased_out = gx_state::store::resolve(r.slots, ObjRef::from_u32(rec.scope))
                .and_then(|si| r.slots.get(usize::from(si)))
                .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT != 0);
            phased_out.then_some(*rec)
        })
        .collect()
}

/// Re-adds any continuous-effect record that expired while its affected
/// permanent was still phased out (CR 702.26f broken).
fn restore_phased_out_ce<G: Layout>(
    g: &mut Game<G>,
    was: &[CeRecord],
) -> Result<(), Refusal> {
    let mut restore = Vec::new();
    {
        let r = g.g.regions();
        let bf = zone::battlefield(r.n);
        for rec in was {
            let still_live = r.ce.iter().enumerate().any(|(k, cur)| {
                let free = r
                    .ce_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) != 0);
                !free
                    && cur.routine == rec.routine
                    && cur.part == rec.part
                    && cur.scope == rec.scope
            });
            let still_out = gx_state::store::resolve(r.slots, ObjRef::from_u32(rec.scope))
                .and_then(|si| r.slots.get(usize::from(si)))
                .is_some_and(|s| s.zone == bf && s.status & status::PHASED_OUT != 0);
            if !still_live && still_out {
                restore.push(*rec);
            }
        }
    }
    for rec in restore {
        emit_ce_add(g, &rec)?;
    }
    Ok(())
}
