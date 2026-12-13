// group: Cr7xxLedgerA + HOMES + SCOPED + POINTS + PLAN
//! `gx-scenario::run::engine::mutant::cr_7xx_ledger_a`: a wrong engine of its
//! own for each of the CR 703 to 712 ids whose only kill belonged to a
//! neighbour id (#4806). Each row names exactly one id and the scenario stem
//! it must fail on an `[expect]` fact. Store breaks run in the `after` hook;
//! the others are engine points in `gx-core` and `gx-view` behind
//! `gx_state::mutant::on("name")` (debug builds only, compiled out of a
//! normal build).

use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::zone::{self, status};
use gx_view::ce::part::copy_val;

group! {
    Cr7xxLedgerA;
    /// The untap step untaps the permanents of the seat after the active seat, not the
    /// active seat's own (CR 703.4c).
    UntapNextSeat,
    /// The precombat-main action puts a +1/+1 counter on a Saga, not a lore counter (CR 703.4f).
    LoreStepPutsPlusOne,
    /// A battle with no protector is re-chosen while an attacker still attacks it (CR 704.5x).
    ProtectorChosenWhileAttacked,
    /// A permanent leaving in a check sees the state after the others left, so its
    /// "another creature dies" trigger hears none of them (CR 704.8).
    LeaverSeesStateAfterOthers,
    /// A die is numbered 0 to N-1, not 1 to N (CR 706.1a).
    DieNumberedFromZero,
    /// A results table reads a die's result below the top range: a result in "N+" is read lower (CR 706.3a).
    DieTopRangeUnreachable,
    /// An effect without a results table reads the number of sides, not the result (CR 706.4).
    DieReadsItsSides,
    /// A token copy has no colour: the colour is not copied with the values (CR 707.2a).
    TokenCopyLosesColour,
    /// A token copy of a double-faced permanent shows the front face though the original shows the back (CR 707.8a).
    TokenCopyShowsFront,
    /// A split spell cast as one half resolves as the other half (CR 709.3b).
    OtherHalfOnStack,
    /// A split card that left the stack keeps the half it was cast as: its mana value is that half's (CR 709.4b).
    SplitKeepsHalfOffStack,
    /// A flipped permanent that left the battlefield is still the flipped card (CR 710.2).
    FlipKeptOffBattlefield,
    /// A double-faced card cast transformed has the front face's types as well as the back's (CR 712.6b).
    TransformedCastKeepsFront,
    /// A double-faced permanent with its front face up has the back face's size (CR 712.6c).
    FrontUpShowsBackSize,
    /// A modal double-faced permanent with its back face up has the front face's size (CR 712.6e).
    ModalUpShowsFrontSize,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LoreStepPutsPlusOne, "lore-step-puts-plus-one"),
    (M::ProtectorChosenWhileAttacked, "protector-chosen-while-attacked"),
    (M::LeaverSeesStateAfterOthers, "leaver-sees-state-after-others"),
    (M::DieNumberedFromZero, "die-numbered-from-zero"),
    (M::DieTopRangeUnreachable, "die-top-range-unreachable"),
    (M::DieReadsItsSides, "die-reads-its-sides"),
    (M::OtherHalfOnStack, "other-half-on-stack"),
    (M::TokenCopyLosesColour, "token-copy-loses-colour"),
    (M::TransformedCastKeepsFront, "transformed-cast-keeps-front-types"),
    (M::FrontUpShowsBackSize, "front-up-shows-back-size"),
    (M::ModalUpShowsFrontSize, "modal-up-shows-front-size"),
];

/// No row is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::UntapNextSeat, &["703.4c"], &["the-untap-step-untaps-the-active-seats-permanents"]),
    (
        M::LoreStepPutsPlusOne,
        &["703.4f"],
        &["its-controllers-precombat-main-phase-adds-a-lore-counter-and-chapter-ii-triggers"],
    ),
    (
        M::ProtectorChosenWhileAttacked,
        &["704.5x"],
        &["a-battle-whose-attacker-left-gets-a-new-protector"],
    ),
    (M::LeaverSeesStateAfterOthers, &["704.8"], &["all-state-based-actions-happen-at-once"]),
    (M::DieNumberedFromZero, &["706.1a"], &["a-roll-names-its-die-and-how-many"]),
    (M::DieTopRangeUnreachable, &["706.3a"], &["a-die-roll-result-is-read-by-a-results-table"]),
    (M::DieReadsItsSides, &["706.4"], &["a-die-roll-result-is-read-by-the-effect"]),
    (M::TokenCopyLosesColour, &["707.2a"], &["a-token-copy-has-the-colour-and-types-it-copied"]),
    (M::TokenCopyShowsFront, &["707.8a"], &["a-token-copy-of-a-flipped-face-takes-the-face-up"]),
    (M::OtherHalfOnStack, &["709.3b"], &["a-split-card-is-cast-as-one-half"]),
    (M::SplitKeepsHalfOffStack, &["709.4b"], &["split-halves-combine-outside-the-stack"]),
    (
        M::FlipKeptOffBattlefield,
        &["710.2"],
        &["a-flipped-permanent-keeps-its-cost-and-forgets-on-leaving"],
    ),
    (
        M::TransformedCastKeepsFront,
        &["712.6b"],
        &["a-card-cast-transformed-has-its-back-face-on-the-stack"],
    ),
    (M::FrontUpShowsBackSize, &["712.6c"], &["a-double-faced-card-shows-its-front-face"]),
    (M::ModalUpShowsFrontSize, &["712.6e"], &["a-modal-card-is-cast-as-either-face"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UntapNextSeat, "gx-core::control::step"),
    (M::LoreStepPutsPlusOne, "gx-core::control::step::lore"),
    (M::ProtectorChosenWhileAttacked, "gx-core::control::sba::protector"),
    (M::LeaverSeesStateAfterOthers, "gx-core::trigger::observe"),
    (M::DieNumberedFromZero, "gx-core::exec::arith"),
    (M::DieTopRangeUnreachable, "gx-core::exec::arith"),
    (M::DieReadsItsSides, "gx-core::exec::arith"),
    (M::TokenCopyLosesColour, "gx-view::chars::copy"),
    (M::TokenCopyShowsFront, "gx-core::exec"),
    (M::OtherHalfOnStack, "gx-core::control::resolve"),
    (M::SplitKeepsHalfOffStack, "gx-view::chars::copy"),
    (M::FlipKeptOffBattlefield, "gx-core::control::leave"),
    (M::TransformedCastKeepsFront, "gx-view::chars::copy"),
    (M::FrontUpShowsBackSize, "gx-view::chars::copy"),
    (M::ModalUpShowsFrontSize, "gx-view::chars::copy"),
];

/// The `after` hook reads the slots as they were.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

/// [`M::UntapNextSeat`]: a permanent the action untapped for the active seat
/// is tapped again, and the seat after it has its permanents untapped (CR 703.4c).
fn untap_next_seat<G: Layout>(g: &mut Game<G>, b: &super::Before) {
    let bf = zone::battlefield(g.n());
    let active = usize::from(g.g.regions().turn_plan.active);
    let next = (active + 1) % usize::from(g.seats);
    let was = |i: usize| b.slots.get(i).is_some_and(|o| o.zone == bf && o.status & status::TAPPED != 0);
    let untapped = (g.g.regions().slots.iter().enumerate()).any(|(i, s)| was(i) && s.status & status::TAPPED == 0);
    if !untapped {
        return;
    }
    for i in 0..b.slots.len() {
        let Some(now) = g.g.regions().slots.get(i).copied().filter(|s| s.zone == bf) else {
            continue;
        };
        let ctl = usize::from(now.controller());
        if ctl == active && was(i) {
            g.write_slot(i, |s| s.status |= status::TAPPED);
        } else if ctl == next {
            g.write_slot(i, |s| s.status &= !status::TAPPED);
        }
    }
}

impl M {
    /// The store breaks of the slot-wise wrong engines, after an action.
    fn break_slots<G: Layout>(self, g: &mut Game<G>, b: &super::Before) -> Result<(), Refusal> {
        let n = g.n();
        let (bf, stack) = (zone::battlefield(n), zone::stack(n));
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = g.g.regions().slots.get(i).copied() else {
                continue;
            };
            match self {
                M::TokenCopyShowsFront
                    if old.zone == zone::NONE
                        && now.zone == bf
                        && now.status & status::TOKEN != 0
                        && now.face != 0 =>
                {
                    g.write_slot(i, |s| {
                        let patch = copy_val::patch(s.base);
                        s.face = 0;
                        s.base = copy_val::pack(s.card, 0, patch);
                    });
                }
                M::SplitKeepsHalfOffStack
                    if old.zone == stack && now.zone != stack && now.zone != bf && matches!(old.face, 1 | 2) =>
                {
                    g.write_slot(i, |s| s.face = old.face);
                }
                M::FlipKeptOffBattlefield
                    if old.zone == bf && now.zone != bf && old.status & status::FLIPPED != 0 =>
                {
                    g.write_slot(i, |s| {
                        s.status |= status::FLIPPED;
                        s.face = old.face;
                    });
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl super::hooks::Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self == M::UntapNextSeat {
            untap_next_seat(g, b);
        }
        self.break_slots(g, b)
    }
}

#[cfg(test)]
mod tests {
    use super::SCOPED;
    use crate::{ledger, run};

    /// Each wrong engine passes nothing it should fail: its scenario passes on
    /// the real engine and fails on an `[expect]` fact on the wrong one.
    #[test]
    fn every_wrong_engine_fails_its_scenario_on_an_expectation() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        for &(m, ids, stems) in SCOPED {
            assert_eq!(ids.len(), 1, "{m:?}: one id per row");
            for stem in stems {
                let path = std::fs::read_dir(root.join("scenarios"))
                    .expect("scenarios")
                    .filter_map(|d| d.ok())
                    .map(|d| d.path().join(format!("{stem}.scn")))
                    .find(|p| p.is_file())
                    .unwrap_or_else(|| panic!("no scenario {stem}"));
                let path = path.as_path();
                let good = run::run_file(&root, path, &pin, &mut run::CoreEngine::new());
                assert_eq!(good.outcome, run::Outcome::Pass, "{stem}: {good:?}");
                let mutant = crate::run::engine::Mutation::Cr7xxLedgerA(m);
                let (bad, why) = run::run_file_traced(&root, path, &pin, &mut run::CoreEngine::mutant(mutant));
                assert_eq!(why, Some(run::Failure::Expectation), "{m:?} on {stem}: {bad:?}");
            }
        }
    }
}
