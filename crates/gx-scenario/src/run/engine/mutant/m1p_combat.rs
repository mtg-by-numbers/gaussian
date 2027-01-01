//! `gx-scenario::run::engine::mutant::m1p_combat`: the wrong engines of the
//! M1P-10 lane. Seam stub (M1P-0a): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1pCombat;
    /// "Controlled by the defending player" compiles to "controlled by an
    /// opponent": a creature of a seat the source does not attack is a legal
    /// target (CR 506.2 broken).
    DefendingIsAnyOpponent,
    /// "Whenever one or more creatures you control attack" lowers to one
    /// trigger per attacking creature: a declaration of two creatures
    /// triggers twice (wrong, CR 508.3d).
    AttackBatchPerAttacker,
    /// "Its controller" on an attack trigger lowers to `PlayerRef::ActivePlayer`
    /// instead of `PlayerRef::ControllerOf(ObjRef::EventSubject)`, reading the
    /// attacking player at trigger time instead of the creature's controller at
    /// resolution time (wrong, CR 508.3a, 608.2h).
    AttackControllerIsActive,
    /// "One or more creatures attack you and aren't blocked" lowers to one
    /// trigger for each unblocked attacker instead of one for the declaration
    /// (wrong, CR 603.2c).
    UnblockedBatchPerAttacker,
    /// "One or more creatures attack you and aren't blocked" lowers with no test
    /// of whom they attack: an unblocked attacker of any player triggers it
    /// (wrong, CR 508.1b).
    UnblockedBatchAnyDefender,
    /// "That player" of such a trigger lowers to the controller of the trigger's
    /// source, not the attackers' controller (wrong, CR 508.1, 608.2c).
    UnblockedBatchPlayerIsYou,
    /// "That player" of "whenever a player attacks one of your opponents" lowers to the
    /// attacking player, not the one attacked (wrong, CR 508.3e).
    AttackedPlayerIsTheAttacker,
    /// "The attacking player" lowers to the ability's controller (wrong, CR 506.2).
    AttackingPlayerIsYou,
    /// A condition on the player attacked ("a player who has more life than you") is asked again
    /// as the ability resolves (wrong, CR 508.3a, 603.4).
    AttackedPlayerTestedAgain,
    /// "A player who is ..." of an event, "the monarch" among them, is the ability's controller (wrong, CR 726.1).
    MatchedPlayerIsYou,
    /// How many of a declaration's attackers attack, or attacked, you is counted over the
    /// battlefield as the ability resolves (wrong, CR 608.2h).
    AttackersOfYouOnTheBattlefield,
    /// "If they attacked you" is asked again, of the creatures that still attack, as the ability
    /// resolves (wrong, CR 508.6).
    AttackedYouAskedAgain,
    /// "You get an additional step" adds it to whoever's turn it is (wrong, CR 500.10a).
    AddedPartInAnyTurn,
    /// An added beginning phase is its upkeep step alone (wrong, CR 501.1).
    AddedBeginningIsAnUpkeep,
    /// An added upkeep step brings an untap and a draw step (wrong, CR 500.10).
    AddedUpkeepIsABeginningPhase,
    /// "The first upkeep each turn" is the first one the source hears (wrong, CR 603.2).
    FirstUpkeepIsOnceEachTurn,
    /// "If a Pirate and a Vehicle attacked" asks for the first of the two alone (wrong, CR 508.6).
    AttackedByTheFirstKindAlone,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DefendingIsAnyOpponent,
        &["506.2"],
        &["an-attackers-defending-player-is-the-seat-it-attacks"],
    ),
    (
        M::AttackBatchPerAttacker,
        &["508.3d"],
        &["one-or-more-creatures-you-control-attack-triggers-once"],
    ),
    (
        M::AttackControllerIsActive,
        &["508.3a", "608.2h"],
        &["an-attack-trigger-reads-the-attacking-creatures-controller-on-resolution", "a-real-damage-trigger-gives-life-to-the-controller-of-the-dealing-creature"],
    ),
    (
        M::UnblockedBatchPerAttacker,
        &["509.3g"],
        &["a-real-unblocked-attack-by-two-creatures-triggers-once"],
    ),
    (
        M::UnblockedBatchAnyDefender,
        &["508.3f"],
        &["a-real-unblocked-attack-on-another-player-does-not-trigger"],
    ),
    (
        M::UnblockedBatchPlayerIsYou,
        &["509.3g"],
        &["a-real-unblocked-attack-on-you-hands-the-artifact-to-the-attacker"],
    ),
    (
        M::AttackedPlayerIsTheAttacker,
        &["508.3e"],
        &["a-real-draw-for-an-attack-on-a-richer-opponent-names-attacker-and-attacked"],
    ),
    (
        M::AttackingPlayerIsYou,
        &["506.2"],
        &["a-real-attacking-player-loses-life-and-takes-the-artifact-of-the-player-they-hit"],
    ),
    (
        M::AttackedPlayerTestedAgain,
        &["508.3a"],
        &["a-real-attack-on-the-richest-player-counts-though-they-lose-life-after"],
    ),
    (
        M::MatchedPlayerIsYou,
        &["726.1"],
        &[
            "a-real-creature-gains-its-keywords-as-it-attacks-the-monarch",
            "a-real-ability-draws-in-the-end-step-of-the-monarch-and-of-no-one-else",
        ],
    ),
    (
        M::AttackersOfYouOnTheBattlefield,
        &["608.2h"],
        &[
            "two-attackers-that-left-were-still-attacking-you",
            "an-attacker-that-left-was-attacking-your-planeswalker-that-left-after-it",
            "an-attacker-that-died-attacked-you-so-its-controller-draws-nothing",
            "a-creature-put-into-the-attack-is-none-of-those-that-attacked",
        ],
    ),
    (
        M::AttackedYouAskedAgain,
        &["508.6"],
        &["an-opponents-only-attacker-is-gone-and-they-attacked-you-still"],
    ),
    (M::AttackedByTheFirstKindAlone, &["603.4"], &["two-kinds-that-attacked-together-are-asked-for-as-attackers-are-declared"]),
    (M::AddedPartInAnyTurn, &["500.10"], &["a-real-copied-ability-gives-no-upkeep-step-in-another-players-turn"]),
    (M::AddedBeginningIsAnUpkeep, &["501.1"], &["a-real-sphinx-adds-a-whole-beginning-phase-after-the-second-main-phase", "a-real-curse-adds-a-beginning-phase-to-the-enchanted-players-turn"]),
    (M::AddedUpkeepIsABeginningPhase, &["500.10"], &["a-real-ogres-damage-adds-that-many-upkeep-steps-after-the-combat-phase"]),
    (M::FirstUpkeepIsOnceEachTurn, &["500.10"], &["a-real-curse-that-comes-after-the-first-upkeep-does-nothing-in-an-added-one"]),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DefendingIsAnyOpponent, "gx-prog::filter"),
    (M::AttackBatchPerAttacker, "gx-front::lower::lanes::m1p_combat"),
    (M::AttackControllerIsActive, "gx-front::lower::filter"),
    (M::UnblockedBatchPerAttacker, "gx-front::lower::atkdef"),
    (M::UnblockedBatchAnyDefender, "gx-front::lower::atkdef"),
    (M::UnblockedBatchPlayerIsYou, "gx-front::lower::players"),
    (M::AttackedPlayerIsTheAttacker, "gx-front::lower::players"),
    (M::AttackingPlayerIsYou, "gx-front::lower::players"),
    (M::AttackedPlayerTestedAgain, "gx-compile::routine::flow"),
    (M::MatchedPlayerIsYou, "gx-front::lower::dmgtrig"),
    (M::AttackersOfYouOnTheBattlefield, "gx-compile::routine::attackers"),
    (M::AttackedYouAskedAgain, "gx-front::lower::lanes::m1p_raid"),
    (M::AttackedByTheFirstKindAlone, "gx-front::lower::lanes::m1p_raid"),
    (M::AddedPartInAnyTurn, "gx-compile::routine::m1p_combat"),
    (M::AddedBeginningIsAnUpkeep, "gx-compile::routine::m1p_combat"),
    (M::AddedUpkeepIsABeginningPhase, "gx-compile::routine::m1p_combat"),
    (M::FirstUpkeepIsOnceEachTurn, "gx-compile::layout::nth"),
];

/// The wrong-compile toggle a mutant turns on in `gx_front::toggle` and
/// `gx_compile::toggle` (`None` for an engine hook).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::DefendingIsAnyOpponent => None,
        M::AttackBatchPerAttacker => Some("attack-batch-per-attacker"),
        M::AttackControllerIsActive => Some("attack-controller-is-active"),
        M::UnblockedBatchPerAttacker => Some("unblocked-batch-per-attacker"),
        M::UnblockedBatchAnyDefender => Some("unblocked-batch-any-defender"),
        M::UnblockedBatchPlayerIsYou => Some("unblocked-batch-player-is-you"),
        M::AttackedPlayerIsTheAttacker => Some("attacked-player-is-the-attacker"),
        M::AttackingPlayerIsYou => Some("attacking-player-is-you"),
        M::AttackedPlayerTestedAgain => Some("attacked-player-tested-again"),
        M::MatchedPlayerIsYou => Some("matched-player-is-you"),
        M::AttackersOfYouOnTheBattlefield => Some("attackers-of-you-counted-on-the-battlefield"),
        M::AttackedYouAskedAgain => Some("attacked-you-asked-again"),
        M::AttackedByTheFirstKindAlone => Some("attacked-by-the-first-kind-alone"),
        M::AddedPartInAnyTurn => Some("added-part-in-any-turn"),
        M::AddedBeginningIsAnUpkeep => Some("added-beginning-is-an-upkeep"),
        M::AddedUpkeepIsABeginningPhase => Some("added-upkeep-is-a-beginning-phase"),
        M::FirstUpkeepIsOnceEachTurn => Some("first-upkeep-is-once-each-turn"),
    }
}

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
