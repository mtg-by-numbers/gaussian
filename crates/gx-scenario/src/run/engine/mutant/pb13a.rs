//! `gx-scenario::run::engine::mutant::pb13a`: the wrong engines of the
//! partial burndown lane 13a (CR 122.1c, 122.1h, 122.1i, 122.1j), the rules a
//! counter kind carries by itself.
//!
//! - `ShieldPerCounter` spends a shield counter for every shield counter the
//!   permanent has on one destruction (CR 122.1c broken): the replacement
//!   spends one counter, whatever the count.
//! - `FinalityIgnored` does not read finality counters (CR 122.1h broken): the
//!   counter is filed under a kind no rules entry reads, so a permanent that
//!   would be put into a graveyard from the battlefield goes there.
//! - `RadAtUpkeep` fires a seat's rad ability at its upkeep (CR 122.1i
//!   broken) instead of at the beginning of its precombat main phase.
//! - `HoneOnEquipment` gives the +1/+0 of a hone counter to the Equipment
//!   itself (CR 122.1j broken) instead of the creature it is attached to.

use super::super::{Game, Layout};
use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_prog::subtype_kinds::ty::LAND;
use gx_state::event::counter;
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::sba_cand::counter::{HONE, SHIELD, counters_in};
use gx_view::derive::Program as _;

group! {
    Pb13a;
    /// One shield counter spent per shield counter on the permanent, on a
    /// single destruction (CR 122.1c broken).
    ShieldPerCounter,
    /// Finality counters are not read: the permanent goes to the graveyard
    /// (CR 122.1h broken).
    FinalityIgnored,
    /// The rad ability fires at the seat's upkeep (CR 122.1i broken).
    RadAtUpkeep,
    /// A hone counter pumps the Equipment, not the creature it equips
    /// (CR 122.1j broken).
    HoneOnEquipment,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it. None: every one is claim-scoped, so one rule's guard is never
/// killed by another rule's wrong engine.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ShieldPerCounter,
        &["122.1c"],
        &["a-shield-counter-replaces-a-destruction"],
    ),
    (
        M::FinalityIgnored,
        &["122.1h"],
        &["a-finality-counter-exiles-instead"],
    ),
    (
        M::RadAtUpkeep,
        &["122.1i"],
        &["rad-counters-mill-at-the-precombat-main"],
    ),
    (
        M::HoneOnEquipment,
        &["122.1j"],
        &["hone-counters-pump-the-equipped-creature"],
    ),
];

/// The module (the rule-map `Home` cell) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ShieldPerCounter, "gx-core::replace::counters"),
    (M::FinalityIgnored, "gx-view::repl_index"),
    (M::RadAtUpkeep, "gx-core::control::rad"),
    (M::HoneOnEquipment, "gx-view::ce"),
];

/// The snapshot and hook plan: `ShieldPerCounter` reads the shield counters
/// each slot held before the action, and `RadAtUpkeep` reads the step the
/// action left; the other two read no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, true)
}

/// Each slot's shield counters before an action, for [`M::ShieldPerCounter`].
struct Saved {
    shields: Vec<(usize, u32)>,
}

impl Hooks for M {
    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        _code: Option<gx_prog::op::Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn std::any::Any>> {
        if self != M::ShieldPerCounter {
            return None;
        }
        let r = g.g.regions();
        let shields = every_slot(r.slots, r.counter_spill, SHIELD);
        Some(Box::new(Saved { shields }))
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::ShieldPerCounter => {
                let Some(saved) = saved.and_then(|s| s.downcast_ref::<Saved>()) else {
                    return Ok(());
                };
                let spent: Vec<(u32, u32)> = {
                    let r = g.g.regions();
                    let now = every_slot(r.slots, r.counter_spill, SHIELD);
                    saved
                        .shields
                        .iter()
                        .filter_map(|&(si, was)| {
                            let left = now
                                .iter()
                                .find(|&&(j, _)| j == si)
                                .map_or(0, |&(_, n)| n);
                            if left >= was {
                                return None;
                            }
                            let slot = r.slots.get(si)?;
                            let obj = ObjRef {
                                slot: si as u16,
                                incarnation: slot.incarnation,
                            };
                            Some((obj.to_u32(), left))
                        })
                        .collect()
                };
                for (obj, left) in spent {
                    // The whole pile goes, not the one counter the rule spends
                    // (CR 122.1c): two counters spend two on one destruction.
                    let Some(n) = u16::try_from(left).ok().filter(|&n| n != 0) else {
                        continue;
                    };
                    let ev = Event::new(EventKind::RemoveCounters, 0)
                        .with_a(obj)
                        .with_c(u32::from(SHIELD) | u32::from(n) << 8);
                    g.emit(ev)?;
                }
                Ok(())
            }
            M::HoneOnEquipment => hone_points_at_itself(g),
            M::RadAtUpkeep => rad_at_upkeep(g, b),
            M::FinalityIgnored => Ok(()),
        }
    }
}

/// Every live slot's counters of kind `id` now.
fn every_slot(slots: &[Slot], spill: &[CounterCell], id: u8) -> Vec<(usize, u32)> {
    slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.zone != zone::NONE)
        .map(|(si, s)| (si, counters_in(spill, s, id)))
        .collect()
}

/// [`M::HoneOnEquipment`]: the +1/+0 lands on the Equipment itself, which is
/// what the built-in hone part's `ATTACHED` filter reads when the Equipment's
/// attached-to link points at the Equipment.
fn hone_points_at_itself<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let r = g.g.regions();
    let none = ObjRef::NONE.to_u32();
    let own: Vec<usize> = r
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.attached != none && counters_in(r.counter_spill, s, HONE) != 0)
        .map(|(si, _)| si)
        .collect();
    for si in own {
        g.write_slot(si, |s| {
            s.attached = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32()
        });
    }
    Ok(())
}

/// [`M::RadAtUpkeep`] (CR 122.1i): the active seat's rad ability fires at its
/// upkeep, not at the beginning of its precombat main phase: mill the seat's
/// rad counters, then lose 1 life and remove a rad counter per nonland milled.
fn rad_at_upkeep<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    const UPKEEP: u8 = 1;
    let r = g.g.regions();
    // Once, at the step's first action: not at every action the upkeep poses.
    if r.turn_plan.cursor != UPKEEP || b.cursor == UPKEEP {
        return Ok(());
    }
    let seat = r.turn_plan.active;
    let n = r.seats.get(usize::from(seat)).map_or(0, |s| s.rad);
    if n == 0 {
        return Ok(());
    }
    for ev in mill_rows(g, seat, u32::from(n)) {
        g.emit(ev)?;
    }
    Ok(())
}

/// The rows a rad trigger stages for `seat` milling `n` cards: one `ZoneMove`
/// per card, then the life loss and the rad counters for the nonlands among
/// them (CR 122.1i; the same shape `gx-core::control::rad` reads).
pub fn mill_rows<G: Layout>(g: &mut Game<G>, seat: u8, n: u32) -> Vec<Event> {
    let r = g.g.regions();
    let lib = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat)));
    let graveyard = zone::graveyard(usize::from(seat));
    let mut out = Vec::new();
    let mut nonlands = 0u32;
    for &si in lib.iter().take(n as usize) {
        let Some(slot) = r.slots.get(usize::from(si)) else {
            continue;
        };
        let obj = ObjRef {
            slot: si,
            incarnation: slot.incarnation,
        };
        if g.prog.face(slot.card, slot.face).types & LAND == 0 {
            nonlands += 1;
        }
        out.push(Event::zone_move(
            0,
            obj.to_u32(),
            pack_dest(graveyard, Pos::Top),
            Cause::Mill,
        ));
    }
    if nonlands != 0 {
        let k = u16::try_from(nonlands).unwrap_or(u16::MAX);
        out.push(Event::new(EventKind::LoseLife, 0).with_seat(seat).with_b(u32::from(k)));
        out.push(
            Event::new(EventKind::RemoveCounters, 0)
                .with_seat(seat)
                .with_c(u32::from(counter::RAD) | u32::from(k) << 8),
        );
    }
    out
}
