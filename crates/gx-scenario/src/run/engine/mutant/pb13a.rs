//! `gx-scenario::run::engine::mutant::pb13a`: the wrong engines of the
//! partial burndown lane 13a (CR 122.1c, 122.1h), the rules a counter kind
//! carries by itself.
//!
//! - `ShieldPerCounter` spends a shield counter for every shield counter the
//!   permanent has on one destruction (CR 122.1c broken): the replacement
//!   spends one counter, whatever the count.
//! - `FinalityIgnored` does not read finality counters (CR 122.1h broken): the
//!   counter is filed under a kind no rules entry reads, so a permanent that
//!   would be put into a graveyard from the battlefield goes there.

use super::super::{Game, Layout};
use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::zone;
use gx_view::sba_cand::counter::{SHIELD, counters_in};

group! {
    Pb13a;
    /// One shield counter spent per shield counter on the permanent, on a
    /// single destruction (CR 122.1c broken).
    ShieldPerCounter,
    /// Finality counters are not read: the permanent goes to the graveyard
    /// (CR 122.1h broken).
    FinalityIgnored,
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
];

/// The module (the rule-map `Home` cell) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ShieldPerCounter, "gx-core::replace::counters"),
    (M::FinalityIgnored, "gx-view::repl_index"),
];

/// The snapshot and hook plan: `ShieldPerCounter` reads the shield counters
/// each slot held before the action; the other reads no snapshot.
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
        _b: &Before,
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
