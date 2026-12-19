// group: Rules7xxB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_scn_7xx_b`: engine points for
//! CR 712 to 903 ids a neighbour's kill used to credit (double-faced cards,
//! Sagas, Adventurers, Classes, preparation, reversals, multiplayer combat).
//! A variant is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    Rules7xxB;
    /// A transforming card is cast back face up by default (wrong, CR 712.8).
    DfcCastBackByDefault,
    /// A modal card's back face is judged castable by its front face's cost (wrong, CR 712.8c).
    CastableJudgesFrontFace,
    /// A double-faced spell enters the battlefield back face up, not as cast (wrong, CR 712.10).
    SpellEntersBackFace,
    /// A double-faced card put onto the battlefield from another zone enters back face up (wrong, CR 712.11).
    PutDfcEntersBackFace,
    /// A permanent that transforms loses the damage marked on it, as a new object (wrong, CR 712.15).
    TransformClearsDamage,
    /// A Saga that is also a creature gets no lore counter at its controller's precombat main phase (wrong, CR 715.1a).
    CreatureSagaNoLoreCounter,
    /// A Saga's final chapter ability is its lowest numbered one (wrong, CR 715.2e).
    SagaFinalIsFirstChapter,
    /// A Saga without read ahead enters with two lore counters (wrong, CR 715.3a).
    SagaEntersWithTwoLore,
    /// A Saga with read ahead enters with one lore counter whatever chapter was chosen (wrong, CR 715.3b).
    ReadAheadEntersWithOne,
    /// A spell cast as an Adventure keeps the card's own characteristics (wrong, CR 716.2).
    InsetSpellKeepsCardFace,
    /// A Class with no level set has every level's abilities (wrong, CR 717.2d).
    LevellessClassHasEveryAbility,
    /// A preparation card shows its prepare spell's characteristics (wrong, CR 723.4).
    PrepareCardShowsSpellFace,
    /// The seat whose cast was reversed loses priority to the next seat (wrong, CR 734.2).
    ReversalPassesPriority,
    /// Only the first defending seat declares blockers (wrong, CR 802.2).
    OneDefendingPlayer,
    /// A defending seat may block creatures attacking other seats (wrong, CR 802.4a).
    BlockerBlocksAnyAttacker,
    /// A Free-for-All attacker may attack only the next seat, attack left (wrong, CR 806.2b).
    FfaAttacksLeftOnly,
    /// A Commander game limits attacks to the seats beside the attacker (wrong, CR 903.2).
    CommanderRangeOfInfluenceOne,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DfcCastBackByDefault, "dfc-cast-back-by-default"),
    (M::CastableJudgesFrontFace, "castable-judges-front-face"),
    (M::SpellEntersBackFace, "spell-enters-back-face"),
    (M::PutDfcEntersBackFace, "put-dfc-enters-back-face"),
    (M::TransformClearsDamage, "transform-clears-damage"),
    (M::CreatureSagaNoLoreCounter, "creature-saga-no-lore-counter"),
    (M::SagaFinalIsFirstChapter, "saga-final-is-first-chapter"),
    (M::SagaEntersWithTwoLore, "saga-enters-with-two-lore"),
    (M::ReadAheadEntersWithOne, "read-ahead-enters-with-one"),
    (M::InsetSpellKeepsCardFace, "inset-spell-keeps-the-card-face"),
    (M::LevellessClassHasEveryAbility, "levelless-class-has-every-ability"),
    (M::PrepareCardShowsSpellFace, "prepare-card-shows-spell-face"),
    (M::ReversalPassesPriority, "reversal-passes-priority"),
    (M::OneDefendingPlayer, "one-defending-player"),
    (M::BlockerBlocksAnyAttacker, "blocker-blocks-any-attacker"),
    (M::FfaAttacksLeftOnly, "ffa-attacks-left-only"),
    (M::CommanderRangeOfInfluenceOne, "commander-range-of-influence-one"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::DfcCastBackByDefault, &["712.8"], &["a-double-faced-card-shows-its-front-face"]),
    (M::CastableJudgesFrontFace, &["712.8c"], &["a-modal-card-is-cast-as-either-face"]),
    (M::SpellEntersBackFace, &["712.10"], &["a-double-faced-card-shows-its-front-face"]),
    (M::PutDfcEntersBackFace, &["712.11"], &["a-double-faced-card-shows-its-front-face"]),
    (M::TransformClearsDamage, &["712.15"], &["transform-turns-the-same-object-over"]),
    (M::TransformClearsDamage, &["701.28c"], &["convert-turns-the-same-object-over"]),
    (M::CreatureSagaNoLoreCounter, &["715.1a"], &["a-creature-saga-attacks-then-is-sacrificed-after-its-final-chapter"]),
    (M::SagaFinalIsFirstChapter, &["715.2e"], &["the-final-chapter-is-the-greatest-number-not-the-count-of-chapters"]),
    (M::SagaEntersWithTwoLore, &["715.3a"], &["a-saga-enters-with-a-lore-counter-and-chapter-i-triggers"]),
    (M::ReadAheadEntersWithOne, &["715.3b"], &["read-ahead-choosing-chapter-3-triggers-only-chapter-iii-that-turn"]),
    (M::ReadAheadEntersWithOne, &["702.155"], &["a-real-read-ahead-saga-chosen-at-chapter-two-skips-chapter-one"]),
    (M::InsetSpellKeepsCardFace, &["716.2"], &["an-adventurer-inset-is-an-instant-or-sorcery-with-its-own-cost"]),
    (M::LevellessClassHasEveryAbility, &["717.2d"], &["a-class-enters-at-level-one-with-its-first-abilities"]),
    (M::PrepareCardShowsSpellFace, &["723.4"], &["the-prepare-spell-is-never-cast-from-its-card"]),
    (M::ReversalPassesPriority, &["734.2"], &["an-illegal-cast-is-reversed-and-its-payments-undone"]),
    (M::OneDefendingPlayer, &["802.2"], &["each-attacked-seat-blocks-only-its-own-attackers"]),
    (M::BlockerBlocksAnyAttacker, &["802.4a"], &["each-attacked-seat-blocks-only-its-own-attackers"]),
    (M::FfaAttacksLeftOnly, &["806.2b"], &["free-for-all-attacks-two-seats-across-the-table"]),
    (M::CommanderRangeOfInfluenceOne, &["903.2"], &["free-for-all-attacks-two-seats-across-the-table"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DfcCastBackByDefault, "gx-core::control::cast"),
    (M::CastableJudgesFrontFace, "gx-core::control::cast::castable"),
    (M::SpellEntersBackFace, "gx-state::zone"),
    (M::PutDfcEntersBackFace, "gx-state::zone"),
    (M::TransformClearsDamage, "gx-state::event"),
    (M::CreatureSagaNoLoreCounter, "gx-core::control::step"),
    (M::SagaFinalIsFirstChapter, "gx-view::sba_cand::saga"),
    (M::SagaEntersWithTwoLore, "gx-core::act::entering"),
    (M::ReadAheadEntersWithOne, "gx-core::control::replace"),
    (M::InsetSpellKeepsCardFace, "gx-view::chars"),
    (M::LevellessClassHasEveryAbility, "gx-view::chars"),
    (M::PrepareCardShowsSpellFace, "gx-view::chars"),
    (M::ReversalPassesPriority, "gx-core::control::priority"),
    (M::OneDefendingPlayer, "gx-core::control::combat"),
    (M::BlockerBlocksAnyAttacker, "gx-core::control::combat"),
    (M::FfaAttacksLeftOnly, "gx-core::control::combat"),
    (M::CommanderRangeOfInfluenceOne, "gx-core::control::combat"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ledger, run};

    /// Each wrong engine fails its scenario on an `[expect]` fact, not a refusal.
    #[test]
    fn every_wrong_engine_fails_its_scenario_on_an_expectation() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        for &(m, _, stems) in SCOPED {
            for stem in stems {
                let file = std::fs::read_dir(root.join("scenarios"))
                    .expect("scenarios")
                    .flatten()
                    .map(|d| d.path().join(format!("{stem}.scn")))
                    .find(|p| p.exists())
                    .expect("scenario file");
                let mutation = run::engine::Mutation::by_name(&format!("{m:?}")).expect("registered");
                let (bad, why) =
                    run::run_file_traced(&root, &file, &pin, &mut run::CoreEngine::mutant(mutation));
                assert_eq!(why, Some(run::Failure::Expectation), "{m:?} on {stem}: {bad:?}");
            }
        }
    }
}
