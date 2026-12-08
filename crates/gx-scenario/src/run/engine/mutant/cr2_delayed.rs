//! `gx-scenario::run::engine::mutant::cr2_delayed`: the wrong engines of the
//! wave-2 `delayed` lane (CR 603.7, 603.12): delayed and reflexive triggers
//! made wrongly. Each is compiled into the spell's routine
//! (`program::cr2_delayed`). Only this group's hooks run while one of its
//! mutations is active.

use super::Before;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::Delayed;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;
use std::any::Any;

group! {
    Cr2Delayed;
    /// The delayed trigger's effect runs as the spell resolves instead of
    /// later (CR 603.7: it waits for its event; 405.6a: it goes on the stack
    /// when it triggers).
    DelayedRunsAtOnce,
    /// The delayed trigger is never created (CR 603.7).
    DelayedNeverMade,
    /// A delayed trigger fires every time its event happens, not once
    /// (CR 603.7b).
    DelayedFiresEveryTime,
    /// The reflexive trigger's effect runs inside the resolving spell and
    /// never uses the stack (CR 603.12).
    ReflexiveRunsAtOnce,
    /// The reflexive trigger is never created (CR 603.12).
    ReflexiveNeverMade,
    /// A reflexive trigger is made once however many times its event
    /// happened in the resolution (CR 603.12a).
    ReflexiveOnce,
    /// A delayed trigger is created before the spell's own instructions, so
    /// an event they cause triggers it (CR 603.7a).
    DelayedMadeFirst,
    /// A delayed trigger belongs to the first seat, not to the controller of
    /// the spell that made it (CR 603.7d, 603.3a).
    DelayedControllerWrong,
    /// An activated ability's delayed trigger is never created (CR 603.7e).
    AbilityDelayNeverMade,
    /// Triggers of several seats go on the stack with the active seat's on
    /// top (CR 603.3b: the active player's go first, so under the others').
    StackNotApnap,
    /// An effect that lasts until its controller's next turn, or while its
    /// source stays on the battlefield, never ends; one whose source is
    /// already gone is made (CR 611.2b).
    DurationsNeverEnd,
    /// A value in a continuous effect is not fixed as the effect is made: the
    /// effect adds the register numbers it should have read (CR 611.2d).
    XNotFixed,
    /// An "until" exile effect omits its link so the delayed routine never
    /// names the exiled card (CR 610.3).
    UntilNamedMissing,
    /// An "until" exile effect exiles its target even when the source has
    /// already left the battlefield (CR 610.3a).
    UntilMovesWhenAlreadyLeft,
    /// A card returned from exile by an "until" effect enters under seat 0's
    /// control instead of its owner's (CR 610.3c).
    UntilReturnsToController,
    /// An "until" return follows a card's slot even after it changed zones
    /// again and became a new object (CR 603.7c).
    UntilFollowsStaleObject,
    /// An "until" phase-out effect omits its link so the delayed routine never
    /// phases the permanent back in (CR 610.4).
    UntilPhaseNeverReturns,
    /// A permanent phased out "until" an event lacks the until flag and
    /// wrongly phases in during its controller's untap step (CR 610.4a).
    UntilPhaseInAtUntap,
    /// An "until" phase-out effect phases out its target even when the source
    /// has already left the battlefield (CR 610.4b).
    UntilPhaseWhenAlreadyLeft,
    /// Phasing a permanent back in early fails to cancel its PHASE_UNTIL
    /// delayed record (CR 610.4a).
    EarlyPhaseInKeepsUntil,
    /// `UNEARTH` is a no-op, so an unearthed permanent is neither marked for
    /// leave-battlefield exile replacement nor given its end-step exile trigger
    /// (CR 702.84a).
    UnearthOpIgnored,
    /// An effect with no stated end lasts only until end of turn (CR 611.2a).
    IndefiniteEndsAtTurn,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::DelayedRunsAtOnce, &["603.7", "405.6a"]),
    (M::DelayedNeverMade, &["603.7"]),
    (M::DelayedFiresEveryTime, &["603.7b"]),
    (M::ReflexiveRunsAtOnce, &["603.12"]),
    (M::ReflexiveNeverMade, &["603.12"]),
    (M::DelayedMadeFirst, &["603.7a"]),
    (M::ReflexiveOnce, &["603.12a"]),
    (M::DelayedControllerWrong, &["603.7d", "603.3a"]),
    (M::AbilityDelayNeverMade, &["603.7e", "610.2"]),
    (M::StackNotApnap, &["603.3b", "405.3"]),
    (M::DurationsNeverEnd, &["611.2b"]),
    (M::XNotFixed, &["611.2d"]),
    (M::UntilNamedMissing, &["610.3"]),
    (M::UntilMovesWhenAlreadyLeft, &["610.3a"]),
    (M::UntilReturnsToController, &["610.3c"]),
    (M::UntilPhaseNeverReturns, &["610.4"]),
    (M::UntilPhaseInAtUntap, &["610.4a"]),
    (M::UntilPhaseWhenAlreadyLeft, &["610.4b"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UntilFollowsStaleObject,
        &["603.7c"],
        &["exile-until-leaves-skips-a-card-that-left-exile"],
    ),
    (
        M::EarlyPhaseInKeepsUntil,
        &["610.4a"],
        &["phase-in-cancels-until-and-skips-indirect-attachments"],
    ),
    (
        M::IndefiniteEndsAtTurn,
        &["611.1"],
        &["an-effect-with-no-stated-end-outlasts-the-turn"],
    ),
    // The hook drops a scenario `op UNEARTH` action, not the op inside a real
    // card's resolving routine (`cr_compile_kw2b::UnearthNotMarked` is that).
    (
        M::UnearthOpIgnored,
        &["702.84", "702.84a"],
        &["an-unearthed-creature-is-exiled"],
    ),
];

impl super::hooks::Hooks for M {
    fn op<G: Layout>(self, _g: &mut Game<G>, code: Opcode, _regs: &[u32; 8]) -> Option<u32> {
        (self == M::UnearthOpIgnored && code == Opcode::Unearth).then_some(0)
    }

    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        code: Option<Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        match self {
            M::StackNotApnap => {
                active_on_top(g);
                None
            }
            M::UntilReturnsToController => {
                let n = g.n();
                let r = g.g.regions();
                let ex = zone::segment(r.order, r.zones, r.index, zone::exile(n)).to_vec();
                Some(Box::new(ex))
            }
            M::EarlyPhaseInKeepsUntil if code == Some(Opcode::PhaseIn) => {
                let r = g.g.regions();
                let saved: Vec<(usize, Delayed)> = r
                    .delayed
                    .iter()
                    .enumerate()
                    .filter(|&(i, d)| {
                        r.delayed_free
                            .get(i / 32)
                            .is_some_and(|w| w & (1 << (i % 32)) == 0)
                            && d.flags & 2 != 0
                    })
                    .map(|(i, d)| (i, *d))
                    .collect();
                Some(Box::new(saved))
            }
            _ => None,
        }
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::DelayedControllerWrong => {
                let r = g.g.regions();
                for (i, d) in r.delayed.iter_mut().enumerate() {
                    let live = r
                        .delayed_free
                        .get(i / 32)
                        .is_some_and(|w| w & (1 << (i % 32)) == 0);
                    if live {
                        d.controller = 0;
                    }
                }
            }
            M::UntilPhaseInAtUntap => {
                let r = g.g.regions();
                for (i, d) in r.delayed.iter_mut().enumerate() {
                    let live = r
                        .delayed_free
                        .get(i / 32)
                        .is_some_and(|w| w & (1 << (i % 32)) == 0);
                    if live {
                        d.flags &= !2;
                    }
                }
            }
            M::UntilFollowsStaleObject => {
                // `DELAY` consumed the link row: the delayed record's
                // `named` is the object, re-pointed at the slot's current
                // incarnation.
                let r = g.g.regions();
                for (i, rec) in r.delayed.iter_mut().enumerate() {
                    let live = r
                        .delayed_free
                        .get(i / 32)
                        .is_some_and(|w| w & (1 << (i % 32)) == 0);
                    if live && rec.named != 0 {
                        let o = ObjRef::from_u32(rec.named);
                        if let Some(s) = r.slots.get(usize::from(o.slot)) {
                            rec.named = ObjRef {
                                slot: o.slot,
                                incarnation: s.incarnation,
                            }
                            .to_u32();
                        }
                    }
                }
            }
            M::UntilReturnsToController => {
                if let Some(ex) = saved.and_then(|s| s.downcast_ref::<Vec<u16>>()) {
                    let bf = zone::battlefield(g.n());
                    for &si in ex {
                        let on_bf = g
                            .g
                            .regions()
                            .slots
                            .get(usize::from(si))
                            .is_some_and(|s| s.zone == bf);
                        if on_bf {
                            g.write_slot(usize::from(si), |s| s.set_controller(0));
                        }
                    }
                }
            }
            M::EarlyPhaseInKeepsUntil => {
                if let Some(rows) = saved.and_then(|s| s.downcast_ref::<Vec<(usize, Delayed)>>()) {
                    let r = g.g.regions();
                    for &(i, rec) in rows {
                        let free = r
                            .delayed_free
                            .get(i / 32)
                            .is_some_and(|w| w & (1 << (i % 32)) != 0);
                        if free
                            && let Some(slot) = r.delayed.get_mut(i)
                            && let Some(w) = r.delayed_free.get_mut(i / 32)
                        {
                            *slot = rec;
                            *w &= !(1 << (i % 32));
                        }
                    }
                }
            }
            M::StackNotApnap => active_on_top(g),
            _ => {}
        }
        Ok(())
    }
}

/// Puts the active seat's stack objects above the others' (a stable
/// partition, so repeating it changes nothing): CR 603.3b backwards.
fn active_on_top<G: Layout>(g: &mut Game<G>) {
    let n = g.n();
    let r = g.g.regions();
    let active = r
        .header.seat_fields
        .get(core::mem::offset_of!(SeatHeader, active))
        .copied()
        .unwrap_or(0);
    let Some(h) = zone::header_of(r.index, zone::stack(n)) else {
        return;
    };
    let (start, len) = (r.zones[h].start as usize, r.zones[h].len as usize);
    let slots = &r.slots;
    if let Some(seg) = r.order.get_mut(start..start + len) {
        seg.sort_by_key(|&s| {
            slots
                .get(usize::from(s))
                .is_none_or(|x| x.controller() != active)
        });
    }
}
