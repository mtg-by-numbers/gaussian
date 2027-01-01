// group: EngDamageSums + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_damage_sums`: wrong engines for the damage a permanent was
//! dealt this turn or a source dealt (CR 120.4, 608.2h) and for excess damage dealt to a player's
//! permanents (CR 120.10). Each variant turns on a cold `gx_state::mutant::on` point in `gx-core`. Debug builds only.

group! {
    EngDamageSums;
    /// The last damage takes the place of what was dealt before.
    SumKeepsTheLast,
    /// Damage by every source counts, where some kind is asked.
    SumOfAnySource,
    /// Every player's sources count, where one player's are asked.
    SumOfEveryController,
    /// Excess damage counts for another player than the permanent's controller.
    ExcessOfTheNextPlayer,
    /// A source counts for whoever asks, not for the player who controlled it.
    SourcesOfEveryPlayer,
    /// The points of all of a player's sources count as one source's.
    MostIsTheTotal,
    /// Combat damage to a creature counts where damage to a player is asked.
    CombatDamageToAnything,
    /// Damage dealt to a player counts for that player, not for the source's controller.
    DealtForTheDamaged,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SumKeepsTheLast, "damage-sum-keeps-the-last"),
    (M::SumOfAnySource, "damage-sum-counts-any-source"),
    (M::SumOfEveryController, "damage-sum-of-every-controller"),
    (M::ExcessOfTheNextPlayer, "excess-watch-of-the-next-player"),
    (M::SourcesOfEveryPlayer, "source-sum-of-every-controller"),
    (M::MostIsTheTotal, "source-sum-is-the-total"),
    (
        M::CombatDamageToAnything,
        "source-sum-of-combat-damage-to-a-permanent",
    ),
    (
        M::DealtForTheDamaged,
        "damage-dealt-counts-for-the-damaged",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const TOKENS: &str = "a-real-creature-leaves-a-token-for-each-damage-dealt-to-it-this-turn";
const AS_MUCH: &str = "a-real-ability-deals-as-much-damage-as-its-target-was-dealt-this-turn";
const NAMES: &str = "a-real-creature-counts-damage-dealt-to-it-by-others-of-its-name";
const EACH: &str = "each-player-draws-for-the-damage-their-sources-dealt-a-real-creature";
const EXCESS: &str = "a-real-end-step-trigger-asks-for-excess-damage-to-a-permanent-of-an-opponent";
const CASE: &str = "a-real-case-is-solved-by-damage-of-three-sources-its-controller-had";
const MOST: &str = "a-real-commander-makes-a-token-once-one-source-dealt-five-damage";
const LAND: &str = "a-land-counts-the-noncombat-damage-your-red-sources-dealt-this-turn";
const COMBAT: &str = "a-real-spell-counts-the-creatures-that-dealt-combat-damage-to-a-player";

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SumKeepsTheLast, &["120.4"], &[TOKENS, AS_MUCH]),
    (M::SumOfAnySource, &["120.4"], &[NAMES, LAND]),
    (M::SumOfEveryController, &["120.4"], &[EACH]),
    (M::ExcessOfTheNextPlayer, &["120.10"], &[EXCESS]),
    (M::SourcesOfEveryPlayer, &["120.4"], &[CASE]),
    (M::MostIsTheTotal, &["120.4"], &[MOST]),
    (M::CombatDamageToAnything, &["120.4"], &[COMBAT]),
    (M::DealtForTheDamaged, &["608.2h"], &[LAND]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SumKeepsTheLast, "gx-core::act::tally::sums"),
    (M::SumOfAnySource, "gx-core::act::tally::sums"),
    (M::SumOfEveryController, "gx-core::exec::tally"),
    (M::ExcessOfTheNextPlayer, "gx-core::act::tally::sums"),
    (M::SourcesOfEveryPlayer, "gx-core::exec::tally"),
    (M::MostIsTheTotal, "gx-core::exec::tally"),
    (M::CombatDamageToAnything, "gx-core::act::tally::sums"),
    (M::DealtForTheDamaged, "gx-core::act::tally::sums"),
];
