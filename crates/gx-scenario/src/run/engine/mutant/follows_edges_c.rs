// group: FollowsEdgesC + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_c`: edge mutants for
//! switch-off-only `follows` ids of CR 302 to 310 (issue #3481, PR 3). Each
//! keeps the base rule active and breaks one boundary of it, scoped to its
//! real-Oracle scenario.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_core::control::combat::{TARGET_OBJ, split};
use gx_core::legal::{class, class_of};
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Pos, status};
use gx_view::derive::{Buffer, Program};
use gx_view::sba_cand::{counter, counters_in};
use std::any::Any;

/// Battle card-type bit (02-signature `types` bit 1).
const BATTLE: u16 = 1 << 1;
/// Planeswalker card-type bit (02-signature `types` bit 11).
const PLANESWALKER: u16 = 1 << 11;

group! {
    FollowsEdgesC;
    /// A planeswalker is offered as an attack target only when its controller
    /// is the seat after the attacker (CR 306.6 broken on the far-seat edge).
    WalkerAttackedOnlyByNextSeat,
    /// Damage to a planeswalker removes at most one loyalty counter (CR 306.8
    /// broken on the "that many" edge).
    WalkerLosesAtMostOneLoyalty,
    /// A planeswalker at 0 loyalty is put into the graveyard only on its
    /// controller's own turn (CR 306.9 broken on the active-seat edge).
    WalkerSurvivesOffTurn,
    /// A battle enters with one defense counter fewer than its printed number
    /// when it comes from the stack (CR 310.4b broken on the off-by-one edge).
    BattleEntersOneShort,
    /// A battle is offered as an attack target only when its controller is
    /// the seat after the attacker (CR 310.5 broken on the far-seat edge).
    BattleAttackedOnlyByNextSeat,
    /// A summoning-sick creature is not offered as a blocker (CR 302.5
    /// broken on the summoning-sickness edge).
    SickCreatureCannotBlock,
}

/// No rule-wide rows: each edge mutant is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::WalkerAttackedOnlyByNextSeat,
        &["306.6"],
        &["a-real-planeswalker-of-a-far-seat-is-attacked-and-dies-at-no-loyalty"],
    ),
    (
        M::WalkerLosesAtMostOneLoyalty,
        &["306.8"],
        &["a-real-planeswalker-of-a-far-seat-is-attacked-and-dies-at-no-loyalty"],
    ),
    (
        M::WalkerSurvivesOffTurn,
        &["306.9"],
        &["a-real-planeswalker-of-a-far-seat-is-attacked-and-dies-at-no-loyalty"],
    ),
    (
        M::BattleEntersOneShort,
        &["310.4b"],
        &["a-real-battle-enters-with-its-printed-defense"],
    ),
    (
        M::BattleAttackedOnlyByNextSeat,
        &["310.5"],
        &["a-real-battle-of-a-far-seat-is-attacked-and-loses-defense"],
    ),
    (
        M::SickCreatureCannotBlock,
        &["302.5"],
        &["a-real-summoning-sick-creature-still-blocks"],
    ),
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::WalkerAttackedOnlyByNextSeat, "gx-core::control::combat"),
    (M::WalkerLosesAtMostOneLoyalty, "gx-core::exec"),
    (M::WalkerSurvivesOffTurn, "gx-core::sba"),
    (M::BattleEntersOneShort, "gx-core::replace"),
    (M::BattleAttackedOnlyByNextSeat, "gx-core::control::combat"),
    (M::SickCreatureCannotBlock, "gx-core::control::combat"),
];

/// Snapshot and hook plan (`HookPlan::of`): `Before.slots` and `Before.turns`
/// plus `Hooks::after`.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

/// The slot's counters of `id` before and now, for every battlefield
/// permanent of card type `bit` that was on the battlefield before.
fn changed<G: Layout>(g: &mut Game<G>, b: &Before, bit: u16, id: u8) -> Vec<(usize, ObjRef, u32, u32)> {
    gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).ok();
    let bf = zone::battlefield(g.n());
    let mut out = Vec::new();
    for (si, old) in b.slots.iter().enumerate() {
        let Some(now) = g.g.regions().slots.get(si).copied() else {
            continue;
        };
        let typed = now.zone == bf
            && old.zone == bf
            && now.incarnation == old.incarnation
            && gx_view::chars::get(&g.d.view(), si)
                .is_some_and(|e| gx_view::chars::types(&e) & bit != 0);
        if typed {
            let o = ObjRef {
                slot: si as u16,
                incarnation: now.incarnation,
            };
            let spill = g.g.facts().counter_spill;
            out.push((si, o, counters_in(spill, old, id), counters_in(spill, &now, id)));
        }
    }
    out
}

/// A planeswalker that lost more than one loyalty counter keeps all but one.
fn walker_loses_at_most_one<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    for (_, o, old, now) in changed(g, b, PLANESWALKER, counter::LOYALTY) {
        if old > now + 1 {
            let back = u32::from(counter::LOYALTY) | (old - now - 1) << 8;
            g.emit(Event::new(EventKind::AddCounters, 0).with_a(o.to_u32()).with_c(back))?;
        }
    }
    Ok(())
}

/// A planeswalker put into the graveyard on another seat's turn returns.
fn walker_survives_off_turn<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    let bf = zone::battlefield(n);
    let active = g.g.regions().turn_plan.active;
    for (si, old) in b.slots.iter().enumerate() {
        let Some(now) = g.g.regions().slots.get(si).copied() else {
            continue;
        };
        let gone = old.zone == bf
            && now.zone != bf
            && zone::kind(now.zone, n) == zone::ZoneKind::Graveyard
            && old.controller() != active
            && g.prog.face(now.card, 0).types & PLANESWALKER != 0;
        if gone {
            g.move_slot_dirty(si, now.zone, bf, Pos::Top)?;
        }
    }
    Ok(())
}

/// A battle that came from the stack loses one defense counter.
fn battle_one_short<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    let bf = zone::battlefield(n);
    for (si, old) in b.slots.iter().enumerate() {
        let Some(now) = g.g.regions().slots.get(si).copied() else {
            continue;
        };
        let entered = now.zone == bf
            && old.zone != bf
            && zone::kind(old.zone, n) == zone::ZoneKind::Stack
            && g.prog.face(now.card, 0).types & BATTLE != 0
            && counters_in(g.g.facts().counter_spill, &now, counter::DEFENSE) > 0;
        if entered {
            let o = ObjRef {
                slot: si as u16,
                incarnation: now.incarnation,
            };
            let c = u32::from(counter::DEFENSE) | 1 << 8;
            g.emit(Event::new(EventKind::RemoveCounters, 0).with_a(o.to_u32()).with_c(c))?;
        }
    }
    Ok(())
}

impl<G: Layout> Game<G> {
    /// Whether the attack code `want` aims at a permanent of card type `bit`
    /// whose controller is not the seat after the active one.
    fn far_attack_target(&mut self, want: u32, bit: u16) -> bool {
        let (_, t) = split(want & 0x00ff_ffff);
        if class_of(want) != class::ATTACK || t < TARGET_OBJ {
            return false;
        }
        let Some(s) = self.g.regions().slots.get((t - TARGET_OBJ) as usize).copied() else {
            return false;
        };
        let next = (self.g.regions().turn_plan.active + 1) % self.n() as u8;
        self.prog.face(s.card, 0).types & bit != 0 && s.controller() != next
    }

    /// Whether `want` is a block code of a summoning-sick creature.
    fn sick_blocker(&mut self, want: u32) -> bool {
        if class_of(want) != class::BLOCK {
            return false;
        }
        let (slot, _) = split(want & 0x00ff_ffff);
        self.g
            .regions()
            .slots
            .get(usize::from(slot))
            .is_some_and(|s| s.status & status::SICK != 0)
    }
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::WalkerLosesAtMostOneLoyalty => walker_loses_at_most_one(g, b),
            M::WalkerSurvivesOffTurn => walker_survives_off_turn(g, b),
            M::BattleEntersOneShort => battle_one_short(g, b),
            _ => Ok(()),
        }
    }

    fn listed<G: Layout>(self, g: &mut Game<G>, want: u32, found: bool) -> bool {
        found
            && !match self {
                M::WalkerAttackedOnlyByNextSeat => g.far_attack_target(want, PLANESWALKER),
                M::BattleAttackedOnlyByNextSeat => g.far_attack_target(want, BATTLE),
                M::SickCreatureCannotBlock => g.sick_blocker(want),
                _ => false,
            }
    }
}
