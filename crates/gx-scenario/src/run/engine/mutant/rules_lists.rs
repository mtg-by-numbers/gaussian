//! `gx-scenario::run::engine::mutant::rules_lists`: the wrong engines that
//! make ids of the rule lists provable (CR 120.4, 120.4b, 120.4d, 700.2,
//! 703.2, 703.3). Each is claim-scoped to the one scenario that exercises its
//! rule, since its fixture breaks a quantity other scenarios read too. A
//! fixture, never a game: the op wrong engines answer `DEAL_DAMAGE` themselves
//! and the turn ones edit the store after the decision that reached a step.

use super::{Before, hooks::Hooks};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use std::any::Any;

/// The scenario whose damage sequence the damage wrong engines break.
const DAMAGE_SCN: &str = "damage-to-a-creature-does-not-destroy-it-until-the-check";

/// `dsl::STEPS` indexes the turn wrong engines read.
const UNTAP: u8 = 0;
const UPKEEP: u8 = 1;

/// Seats are numbered below this; an object reference is not.
const SEAT_LIMIT: u32 = 256;

group! {
    RulesLists;
    /// A damage event skips the replacement stage: prevention never sees it,
    /// so the damage is marked as dealt (CR 120.4b).
    DamageSkipsReplacement,
    /// Damage marks the creature without a damage event ever happening
    /// (CR 120.4d).
    DamageEventNotRecorded,
    /// A creature marked with lethal damage is destroyed by the damage itself,
    /// not by the state-based check that follows (CR 120.4, 120.5).
    MarkedDamageDestroysAtOnce,
    /// A modal spell runs its second mode whichever modes its controller
    /// chose (CR 700.2).
    ChosenModesIgnored,
    /// The untap step gives priority: the new turn's first decision is in it
    /// (CR 703.2).
    UntapGivesPriority,
    /// Priority comes before the untap step's turn-based action is done: the
    /// permanents it untaps are still tapped at the first priority (CR 703.3).
    PriorityBeforeUntap,
}

/// No wrong engine is rule-wide: each reads one scenario's setup.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::MarkedDamageDestroysAtOnce, &["120.4"], &[DAMAGE_SCN]),
    (M::DamageSkipsReplacement, &["120.4b"], &[DAMAGE_SCN]),
    (M::DamageEventNotRecorded, &["120.4d"], &[DAMAGE_SCN]),
    (
        M::ChosenModesIgnored,
        &["700.2"],
        &["choose-two-modes", "a-mode-that-moves-its-target-reads-it"],
    ),
    (
        M::UntapGivesPriority,
        &["703.2"],
        &["untap-and-cleanup-use-no-stack-and-no-priority"],
    ),
    (
        M::PriorityBeforeUntap,
        &["703.3"],
        &["untap-and-cleanup-use-no-stack-and-no-priority"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DamageSkipsReplacement, "gx-core::replace"),
    (M::DamageEventNotRecorded, "gx-state::event"),
    (M::MarkedDamageDestroysAtOnce, "gx-core::exec"),
    (M::ChosenModesIgnored, "gx-ir::ability"),
    (M::UntapGivesPriority, "gx-core::control::step"),
    (M::PriorityBeforeUntap, "gx-core::control::step"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the turn ones read the slots before the action.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {
    /// The damage wrong engines emit the damage event and its result
    /// themselves, in place of `DEAL_DAMAGE`'s sequence.
    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        if code != Opcode::DealDamage
            || !matches!(
                self,
                M::DamageSkipsReplacement | M::DamageEventNotRecorded | M::MarkedDamageDestroysAtOnce
            )
        {
            return None;
        }
        let [src, to, n] = [regs[0], regs[1], regs[2]];
        if to < SEAT_LIMIT {
            return None;
        }
        let dealt = Event::new(EventKind::DamageDealt, 0)
            .with_a(src)
            .with_b(to)
            .with_c(n);
        let mark = Event::new(EventKind::MarkDamage, 0)
            .with_a(to)
            .with_b(src)
            .with_c(n);
        if self != M::DamageEventNotRecorded {
            g.emit(dealt).ok()?;
        }
        g.emit(mark).ok()?;
        if self == M::MarkedDamageDestroysAtOnce {
            destroy_if_lethal(g, to);
        }
        Some(1)
    }

    /// [`M::ChosenModesIgnored`]: each `MODE rK`, which reads the modes the
    /// controller chose, reads the second mode alone instead.
    fn text(self, t: &str) -> Option<String> {
        if self != M::ChosenModesIgnored || !t.contains("MODE r") {
            return None;
        }
        let parts: Vec<String> = t
            .split(';')
            .map(|p| match p.trim_start().strip_prefix("MODE ") {
                Some(r) => format!("{}MUL {r}, #1, #2", &p[..p.len() - p.trim_start().len()]),
                None => p.to_string(),
            })
            .collect();
        Some(parts.join(";"))
    }

    /// The turn wrong engines act once a decision has left the end step for
    /// the next seat's upkeep.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let now = g.g.regions().turn_plan.cursor;
        let arrived = now == UPKEEP && b.cursor != UPKEEP && b.cursor != UNTAP;
        match self {
            M::UntapGivesPriority if arrived => {
                g.g.regions().turn_plan.cursor = UNTAP;
                g.touched(None, None, gx_state::event::facet::TURN_PLAN);
            }
            M::PriorityBeforeUntap if arrived => {
                let tapped: Vec<usize> = {
                    let r = g.g.regions();
                    b.slots
                        .iter()
                        .zip(r.slots.iter())
                        .enumerate()
                        .filter(|(_, (was, is))| {
                            was.status & status::TAPPED != 0 && is.status & status::TAPPED == 0
                        })
                        .map(|(i, _)| i)
                        .collect()
                };
                for si in tapped {
                    g.write_slot(si, |s| s.status |= status::TAPPED);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Destroys the creature `to` when its marked damage is lethal.
fn destroy_if_lethal<G: Layout>(g: &mut Game<G>, to: u32) {
    let o = ObjRef::from_u32(to);
    let si = usize::from(o.slot);
    let Some(slot) = g.g.regions().slots.get(si).copied() else {
        return;
    };
    let lethal = g
        .pt(si)
        .is_some_and(|(_, t)| t > 0 && i32::from(slot.damage) >= i32::from(t));
    if lethal {
        let dest = pack_dest(zone::graveyard(usize::from(slot.owner())), Pos::Top);
        let _ = g.emit(Event::zone_move(0, to, dest, Cause::Effect));
    }
}
