//! `gx-scenario::run::engine::mutant::cr2_status`: the wrong engines of the
//! wave-2 `status` lane: phasing (CR 502.1, 702.26), the seat
//! designations (CR 726, 727, 702.131) and statics gated on board state
//! (CR 611.3a). Each edits the store after an
//! action, outside `emit` (a fixture, never a game), and only while one of
//! this group's mutations is active.

use super::super::{Game, Layout};
use super::Before;
use crate::run::Refusal;
use gx_core::control::combat::require::{is_ring_bearer, is_suspect};
use gx_state::event::{Event, designation};
use gx_state::store::d06_layers::CeRecord;
use std::any::Any;

// The generated registry gives this file a `#[path]`, so its child names its own path.
#[path = "cr2_status/helpers.rs"]
mod helpers;
#[path = "cr2_status/after.rs"]
mod after;
use after::{designations, monstrous_after, phasing_after};
use helpers::{
    clamp_ring_level, copy_ce, grant_ascend_after, live_phased_out_ce, live_ring_bearers,
    pending_repeat_suspect, reapply_suspect, restore_old_ring_bearers, restore_phased_out_ce,
    revive,
};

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
    /// An attachment is read as phased out indirectly whenever its host is
    /// phased out, whatever phased it out: the host's status, not the
    /// attachment's own phase-out, decides (CR 702.26g).
    PhasingIndirectByHostStatus,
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
    /// The monstrous designation survives a zone change: a permanent that
    /// leaves the battlefield and comes back is still monstrous (CR 701.37b).
    MonstrousSurvivesLeaving,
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
    /// An "as long as this is untapped" static applies whether or not its
    /// source is tapped: the condition is written as none (CR 611.3a).
    UntappedGateIgnored,
    /// An "as long as it's attacking" static applies whether or not its
    /// source attacks: the condition is written as none (CR 611.3a, 506.4).
    AttackingGateIgnored,
    /// A "during your turn" static applies on every turn: the condition is
    /// written as none (CR 611.3a, 102.1).
    YourTurnGateIgnored,
    /// "Attacking creatures you control" reads as "creatures you control":
    /// the scope filter's attacking literal is dropped (CR 611.3a, 506.4).
    AttackingScopeIgnored,
    /// "Untapped creatures you control" reads as "creatures you control"
    /// (CR 611.3a, 110.5): the scope filter's tapped literal is dropped.
    TappedScopeIgnored,
    /// "Commander creatures you control" reads as "creatures you control"
    /// (CR 611.3a, 903.3): the scope filter's commander atom is dropped.
    CommanderScopeIgnored,
    /// "Creatures with power 3 or greater" reads as "creatures"
    /// (CR 611.3a, 613.11): the scope filter's power compare is dropped.
    PowerScopeIgnored,
    /// An "as long as you control N or more" static needs one more permanent
    /// than it says (CR 611.3a).
    ControlsCountOffByOne,
    /// An "as long as you control your commander" static is satisfied by any
    /// creature its controller controls, not only a commander it owns
    /// (CR 611.3a).
    CommanderConditionAnyCreature,
    /// An "as long as you have N or more life" static needs `N + 1` life
    /// (CR 611.3a).
    LifeConditionExclusive,
    /// An "as long as you have N more life than your starting life total"
    /// static reads the life total alone: the starting-life base is dropped
    /// (CR 611.3a, 119.1, 103.4).
    LifeOverStartUsesTotal,
    /// A continuous effect on a phased-out permanent does not expire while it
    /// is phased out (CR 702.26f).
    PhasedOutEffectsWait,
    /// Untapping runs before phasing in during the untap step, so a tapped
    /// phased-out permanent phases in still tapped (CR 703.4a).
    UntapBeforePhaseIn,
    /// Phasing out a permanent with attachments emits `Unattach` for each
    /// attachment that phased out (CR 702.26j).
    PhasingEmitsUnattach,
    /// Permanent-form Ascend check is missing: no seat ever gets the city's
    /// blessing from an Ascend permanent (CR 702.131b).
    AscendCheckMissing,
    /// Permanent-form Ascend grants the city's blessing at nine permanents
    /// instead of ten (CR 702.131b).
    AscendStaticAtNine,
    /// The city's blessing is removed once a seat's permanent count drops below
    /// ten (CR 702.131c).
    AscendBlessingDropsAtNine,
    /// Permanent-form Ascend grants the blessing only after enters triggers
    /// have checked, so blessing-gated continuous effects are not reapplied
    /// before trigger checks (CR 702.131d).
    AscendAfterTriggers,
    /// "As this enters, choose a creature type or a colour" is dropped: no
    /// choice is posed as it enters and no mark is written (CR 614.1c).
    EntryChoiceSkipped,
    /// The engine ignores the choice for creature types: a `chosen-type`
    /// filter atom matches every object, and a layer-4 "is the chosen type"
    /// part adds nothing (CR 607.2, 613.1d).
    ChosenAtomIgnoresMark,
    /// "Add one mana of the chosen colour" adds `{C}` instead, so the colour
    /// the ability is linked to is never read (CR 607.2, 106.1).
    ChosenManaColourless,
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
    (M::InitiativeNoCombatSteal, &["727.2"]),
    (M::InitiativeNotHandedOver, &["727.4"]),
    (M::InitiativeRepeatSilent, &["727.5"]),
    (M::MonstrousSurvivesLeaving, &["701.37b"]),
    (M::SuspectEndsAtEot, &["701.60", "701.60a"]),
    (M::UnsuspectIgnored, &["701.60a"]),
    (M::SuspectCopied, &["701.60b"]),
    (M::SuspectNoMenace, &["701.60c"]),
    (M::SuspectCanBlock, &["701.60c"]),
    (M::RepeatSuspectReapplies, &["701.60d"]),
    (M::RingBearerCopied, &["701.54b"]),
    (M::RingBearerCondIgnored, &["701.54e"]),
    (M::MonarchStaticIgnored, &["726.5"]),
    (M::AscendCheckMissing, &["702.131b"]),
    (M::AscendStaticAtNine, &["702.131b"]),
    (M::AscendBlessingDropsAtNine, &["702.131c"]),
    (M::AscendAfterTriggers, &["702.131d"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // The four Ring wrong engines below break the scenario word's program,
    // which a tempt of a real card (`cr_compile_ring`'s scenarios) does not
    // use, so they claim only the scenarios written with that word.
    (
        M::RingKeepsOldBearer,
        &["701.54", "701.54a"],
        &["the-ring-tempts-you-chooses-and-replaces-your-ring-bearer"],
    ),
    (
        M::RingNoLegendary,
        &["701.54c"],
        &[
            "a-phased-out-blocker-escapes-the-ring-sacrifice",
            "the-ring-emblem-gains-all-four-abilities",
        ],
    ),
    (
        M::RingStuckAtOne,
        &["701.54c"],
        &[
            "a-phased-out-blocker-escapes-the-ring-sacrifice",
            "the-ring-emblem-gains-all-four-abilities",
        ],
    ),
    (
        M::RingTemptNeedsCreature,
        &["701.54d"],
        &["the-ring-tempts-you-triggers-even-with-no-creatures"],
    ),
    // The old reading of 702.26g, where every phased-out attachment of a
    // phased-out host counts as "indirect": the scenarios that phase an
    // attachment out only *with* its host cannot see it fail, so the direct
    // phase-out scenario claims it (SS3).
    (
        M::PhasingIndirectByHostStatus,
        &["702.26g"],
        &["a-directly-phased-out-attachment-phases-in-on-its-own"],
    ),
    (
        M::UntapBeforePhaseIn,
        &["703.4a"],
        &["a-permanent-phases-in-and-untaps-in-the-same-step"],
    ),
    (
        M::UntappedGateIgnored,
        &["611.3a", "604.1"],
        &["a-static-applies-only-while-its-source-is-untapped"],
    ),
    (
        M::AttackingGateIgnored,
        &["611.3a"],
        &["a-static-applies-only-while-its-source-is-attacking"],
    ),
    (
        M::YourTurnGateIgnored,
        &["611.3a"],
        &["a-static-applies-only-during-its-controllers-turn"],
    ),
    (
        M::AttackingScopeIgnored,
        &["611.3a"],
        &["a-static-reaches-only-attacking-creatures"],
    ),
    (
        M::TappedScopeIgnored,
        &["611.3a"],
        &["a-static-reaches-only-untapped-creatures"],
    ),
    (
        M::CommanderScopeIgnored,
        &["611.3a"],
        &["a-static-reaches-only-commander-creatures"],
    ),
    // A `613.8a` row would claim the layer-7 threshold scenarios, which
    // this wrong engine leaves alone (SS3).
    (
        M::PowerScopeIgnored,
        &["613.11", "502.3"],
        &["a-rules-part-reads-final-power"],
    ),
    (
        M::ControlsCountOffByOne,
        &["611.3a", "604.1"],
        &["a-static-applies-only-while-you-control-enough-artifacts"],
    ),
    (
        M::CommanderConditionAnyCreature,
        &["611.3a"],
        &["a-static-applies-while-you-control-your-commander"],
    ),
    (
        M::LifeConditionExclusive,
        &["611.3a"],
        &["a-static-applies-while-your-life-is-high"],
    ),
    // The start-life reading is written by one word (`while-life-over-start`),
    // so a row naming it kills only the scenario written for it (SS3).
    (
        M::LifeOverStartUsesTotal,
        &["119.1c"],
        &["a-static-needs-seven-more-life-than-its-start"],
    ),
    // Reading a choice: a `607.2` `ALL` row would claim every scenario that
    // cites 607.2 (a mana link, a layer-4 read), and a `106.1` one the
    // mana-choice scenarios, which these wrong engines leave alone; each is
    // claimed by the scenario written for it (SS3).
    (
        M::ChosenAtomIgnoresMark,
        &["607.2", "607.2d", "613.1d"],
        &["a-lord-pumps-only-the-chosen-type"],
    ),
    (
        M::ChosenManaColourless,
        &["607.2", "607.2d", "106.1"],
        &["mana-of-the-chosen-colour"],
    ),
    // The monarch hand-over: these wrong engines hook a concession only, so
    // a monarch who leaves by a state-based loss cannot see them; the
    // concession scenarios claim them (SS3).
    (
        M::MonarchNotHandedOver,
        &["726.4"],
        &[
            "a-leaving-monarch-hands-the-crown-to-the-active-seat",
            "a-leaving-active-monarch-hands-the-crown-down-the-turn-order",
        ],
    ),
    (
        M::MonarchToNextSeat,
        &["726.4"],
        &[
            "a-leaving-monarch-hands-the-crown-to-the-active-seat",
            "a-leaving-active-monarch-hands-the-crown-down-the-turn-order",
        ],
    ),
    // Entry choices: a `614.1c` `ALL` row would claim the enters-tapped and
    // enters-with-counters scenarios too, which this wrong engine leaves
    // alone, so it is claimed by the entry-choice scenarios (SS3).
    (
        M::EntryChoiceSkipped,
        &["614.1c", "614.12"],
        &[
            "as-it-enters-choose-a-creature-type",
            "as-it-enters-choose-a-colour",
        ],
    ),
];

/// Saved state from `before`: seat designations, any repeat-suspect spell on
/// the stack, any live Ring-bearer records, any CE records on phased-out
/// permanents before the action, and the monstrous permanents before it.
pub(super) struct Held {
    pub(super) seats: Vec<u8>,
    pub(super) repeat_suspect: Option<(u32, usize, CeRecord)>,
    pub(super) ring_bearers: Vec<CeRecord>,
    pub(super) phased_out_ce: Vec<CeRecord>,
    pub(super) monstrous: Vec<usize>,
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
        M::BlessingOneSeat
        | M::AscendAtNine
        | M::AscendStaticAtNine
        | M::AscendBlessingDropsAtNine => designation::CITYS_BLESSING,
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
        let monstrous = if self == M::MonstrousSurvivesLeaving {
            let r = g.g.regions();
            (0..r.facts.len())
                .filter(|&i| gx_state::facts::get(r.facts[i], gx_state::facts::MONSTROUS) != 0)
                .collect()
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
            monstrous,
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
        if self == M::AscendAfterTriggers {
            return grant_ascend_after(g);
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
        if self == M::MonstrousSurvivesLeaving {
            monstrous_after(g, b, saved);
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
