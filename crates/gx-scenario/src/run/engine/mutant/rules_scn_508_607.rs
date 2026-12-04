//! `gx-scenario::run::engine::mutant::rules_scn_508_607`: the wrong engines of
//! the rules chunk for CR 508 to 607 (attacking, casting, activating, triggers, mana abilities, linked abilities). Each breaks one
//! mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES` row), scoped
//! to the scenarios that prove it.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::casting::kick;
use gx_state::zone::{self, status};
use std::any::Any;

group! {
    RulesScn508;
    /// A permanent's "enters tapped" lands after the entry, as a trigger would
    /// put it: the permanent that just entered is untapped (CR 603.6d broken).
    EntryTapLandsLate,
    /// A spell cast without its kicker reads as kicked: the intent declared
    /// as it was cast is lost (CR 607.2i broken).
    DeclinedKickReadsKicked,
    /// Paying any one kicker reads as paying every kicker: an ability that
    /// names one cost reads the others too (CR 607.2i broken).
    KickersReadAsOne,
    /// A multikicker paid several times reads as paid once: the value chosen
    /// as the spell was cast is collapsed (CR 607.2j broken).
    MultikickCountCollapsed,
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EntryTapLandsLate,
        &["603.6d"],
        &["enters-tapped-with-counters-is-static-text-not-a-trigger"],
    ),
    (
        M::DeclinedKickReadsKicked,
        &["607.2i"],
        &["an-if-kicked-ability-reads-whether-the-cost-was-declared"],
    ),
    (
        M::KickersReadAsOne,
        &["607.2i"],
        &["each-kicker-is-read-by-the-ability-that-names-it"],
    ),
    (
        M::MultikickCountCollapsed,
        &["607.2j"],
        &["a-multikicker-ability-reads-the-count-chosen-as-cast"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EntryTapLandsLate, "gx-core::act::entering"),
    (M::DeclinedKickReadsKicked, "gx-core::control::cast"),
    (M::KickersReadAsOne, "gx-core::control::cast"),
    (M::MultikickCountCollapsed, "gx-core::control::cast"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` hook reads the slots as they were before.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let n = g.n();
        let bf = zone::battlefield(n);
        let stack = zone::stack(n);
        let len = g.g.regions().slots.len();
        for si in 0..len {
            let now = g.g.regions().slots[si];
            match self {
                M::EntryTapLandsLate => {
                    let was = b.slots.get(si).map_or(zone::NONE, |s| s.zone);
                    if was != bf && now.zone == bf && now.status & status::TAPPED != 0 {
                        g.write_slot(si, |s| s.status &= !status::TAPPED);
                    }
                }
                M::DeclinedKickReadsKicked => {
                    if now.zone == stack && now.stack_source == 0 && now.cast_flags & kick::MASK == 0
                    {
                        g.write_slot(si, |s| s.cast_flags |= kick::bit(0));
                    }
                }
                M::KickersReadAsOne => {
                    if now.zone == stack && now.stack_source == 0 && now.cast_flags & 3 != 0 {
                        g.write_slot(si, |s| s.cast_flags |= 3);
                    }
                }
                M::MultikickCountCollapsed => {
                    if now.zone == stack
                        && now.stack_source == 0
                        && kick::multi_count(now.cast_flags) > 1
                    {
                        g.write_slot(si, |s| {
                            s.cast_flags = kick::with_multi(s.cast_flags, 1) | (s.cast_flags & !kick::MASK);
                        });
                    }
                }
            }
        }
        Ok(())
    }
}
