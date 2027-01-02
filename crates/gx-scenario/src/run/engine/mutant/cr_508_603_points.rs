// group: Cr508603Points + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_508_603_points`: engine points for
//! declaring attackers (CR 508) and triggered abilities (CR 603) that only a
//! store-rewriting or card-rewriting wrong engine still proved (#6230). Each
//! variant turns on one `gx_state::mutant` point, a wrong branch where the
//! rule is carried out. A variant that replaces a fixture of the same mistake
//! keeps that fixture's name and rows. Compiled in a debug build only.

group! {
    Cr508603Points;
    /// "At the beginning of your upkeep" listens to the draw step (CR 603.2b).
    UpkeepReadAsDraw,
    /// "When this enters" listens to a permanent dying (CR 603.6).
    EnterReadAsDie,
    /// A delayed trigger belongs to the first seat, not to the controller of
    /// the spell that made it (CR 603.7d, 603.3a).
    DelayedControllerWrong,
    /// The reflexive trigger is never created (CR 603.12).
    ReflexiveNeverMade,
    /// A reflexive trigger is made once however many times its event
    /// happened in the resolution (CR 603.12a).
    ReflexiveOnce,
    /// A row of its source becoming unattached hears only the source leaving
    /// the battlefield, not an unattach or a move to another host there
    /// (CR 603.10c).
    UnattachHeardOnlyOnLeave,
    /// A batch trigger's event group is dropped before resolution (CR 603.10).
    EventGroupDropped,
    /// A permanent's "enters tapped" lands after the entry, as a trigger would
    /// put it: the entering move carries no tap (CR 603.6d).
    EntryTapLandsLate,
    /// A waiting trigger goes on the stack only as a step begins, not the next
    /// time a player would receive priority (CR 603.3).
    TriggersWaitForNextStep,
    /// An event while no player could cast a spell, during a step's
    /// turn-based actions, triggers nothing (CR 603.2a).
    TriggersOnlyAtCastingTime,
    /// "You attacked this turn" holds when the seat was attacked, not when it
    /// declared an attacker (CR 508.1).
    AttackedThisTurnReadsDefender,
    /// Declaring attackers taps none of them (CR 508.1f).
    AttackersStayUntapped,
    /// A tax on "you or planeswalkers you control" is served as a tax on the
    /// seat alone, so attacking a planeswalker that seat controls is free
    /// (CR 508.1g, 508.1h).
    TaxIgnoresWalkers,
    /// What a cost to attack or block counts is not paid for: "{1} for each"
    /// costs nothing (CR 508.1h, 509.1d).
    DeclareCostNumberUnread,
    /// A cost to attack or block that is for some creatures alone, or for
    /// blocks of some attackers, is asked of all (CR 508.1h, 509.1d).
    DeclareCostOfEveryCreature,
    /// A cost of {0} to attack or block is taken as no cost, so a requirement
    /// makes the creature attack or block for it (CR 118.5, 508.1d, 509.1c).
    DeclareCostOfZeroIsNone,
    /// Whether an attack can be paid for is judged without the total cost
    /// locked for the declaration (CR 508.1h).
    AttackOfferIgnoresTheTotal,
    /// A condition tested as attackers are declared counts the attacking
    /// creatures only, not every creature its controller has (CR 508.1m).
    AttackCondCountsAttackersOnly,
    /// The declare attackers step starts priority with the seat after the
    /// active one (CR 508.2).
    AttackersPriorityToNext,
    /// A declaration's closing batch is observed for its first attacker only,
    /// so the others' attack triggers never trigger (CR 508.2a).
    AttackBatchObservesFirstOnly,
    /// "A creature you control attacks" tests the seat it attacks, not its
    /// controller (CR 508.3).
    AttackWatchReadsDefendingSeat,
    /// "Whenever you attack a player" triggers once for each attacker, not
    /// once for each player attacked (CR 508.3e).
    AttackAPlayerOncePerAttacker,
    /// A second "enters attacking" effect moves an already-attacking creature
    /// to its own defender (CR 508.4e).
    LastEnterAttackingWins,
    /// A creature that leaves combat no longer counts as having attacked the
    /// player it was declared against (CR 508.7a, 506.4).
    AttackedClearedOnRemoval,
    /// With no attackers only the declare blockers step is skipped: the combat
    /// damage step still happens (CR 508.8).
    DamageStepKeptWithoutAttackers,
    /// A creature that taps to attack is left out of what can pay the cost to
    /// attack: its mana ability with no `{T}` is not counted, and nothing may
    /// sacrifice it for mana (CR 508.1i, 508.1k).
    DeclaredAttackerPaysNothing,
    /// The mana an attack may be paid with is counted as if a chosen attacker's
    /// ability that taps other creatures had to be used, though another source
    /// makes more of them (CR 508.1i, 605.3a).
    DeclaredAttackerAlwaysTapsOthers,
    /// Whether an attack can be paid for is judged by how much mana there could
    /// be alone, not by which abilities can be used together (CR 508.1h, 605.3a).
    AttackCostJudgeUnread,
    /// An attack whose cost the payment judge is not sure about is not offered,
    /// though it can be paid (CR 508.1h).
    AttackCostInDoubtHides,
    /// Whether an attack's cost can be paid is judged on the board as it is
    /// before the attackers tap, so what their tap turns on, turns off or lets
    /// a cost take is missed (CR 508.1f, 508.1i, 602.5b).
    AttackCostJudgedBeforeTheTap,
    /// A mana ability that is off once the attackers are tapped is taken to stay
    /// off, though a land tapped for the cost can turn it on (CR 605.3a, 602.5b).
    AttackCostNothingTurnsOn,
    /// A size that counts untapped permanents is taken to be able to grow while a cost is paid, so an
    /// attack that cannot be paid for is offered (CR 508.1i, 604.3).
    AttackCostUntappedCountInDoubt,
    /// A mana ability that adds as much as its source has power is taken to be able to add more while
    /// a cost is paid, so an attack that cannot be paid for is offered (CR 508.1f, 508.1i).
    AttackCostSizeInDoubt,
    /// An attack is not offered when only what is tapped for its cost turns on the source that pays
    /// the rest (CR 508.1i, 602.5b, 605.3a).
    AttackCostOwnTapsUnread,
    /// No card in hand is discarded for the mana that pays an attack's cost
    /// (CR 605.3a, 508.1i).
    AttackCostKeepsTheHand,
    /// A permanent that leaves the game with its owner is heard by no "leaves the battlefield"
    /// ability (CR 603.6c, 800.4a).
    LeavingWithItsOwnerUnheard,
    /// One that is phased out as it leaves the game with its owner is heard (CR 702.26b).
    PhasedOutLeavingHeard,
    /// A check on blockers does not see what is attached to them (wrong, CR 303.4, 509.1b).
    CombatCheckAttachmentsUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UpkeepReadAsDraw, "upkeep-read-as-draw"),
    (M::EnterReadAsDie, "enter-read-as-die"),
    (M::DelayedControllerWrong, "delayed-controller-wrong"),
    (M::ReflexiveNeverMade, "reflexive-never-made"),
    (M::ReflexiveOnce, "reflexive-once"),
    (M::UnattachHeardOnlyOnLeave, "unattach-heard-only-on-leave"),
    (M::EventGroupDropped, "event-group-dropped"),
    (M::EntryTapLandsLate, "entry-tap-lands-late"),
    (M::TriggersWaitForNextStep, "triggers-wait-for-next-step"),
    (M::TriggersOnlyAtCastingTime, "triggers-only-at-casting-time"),
    (M::AttackedThisTurnReadsDefender, "attacked-this-turn-reads-defender"),
    (M::AttackersStayUntapped, "attackers-stay-untapped"),
    (M::TaxIgnoresWalkers, "tax-ignores-walkers"),
    (M::DeclareCostNumberUnread, "declare-cost-number-unread"),
    (M::DeclareCostOfEveryCreature, "declare-cost-of-every-creature"),
    (M::DeclareCostOfZeroIsNone, "declare-cost-of-zero-is-none"),
    (M::AttackOfferIgnoresTheTotal, "attack-offer-ignores-the-total"),
    (M::AttackCondCountsAttackersOnly, "attack-cond-counts-attackers-only"),
    (M::AttackersPriorityToNext, "attackers-priority-to-next"),
    (M::AttackBatchObservesFirstOnly, "attack-batch-observes-first-only"),
    (M::AttackWatchReadsDefendingSeat, "attack-watch-reads-defending-seat"),
    (M::AttackAPlayerOncePerAttacker, "attack-a-player-once-per-attacker"),
    (M::LastEnterAttackingWins, "last-enter-attacking-wins"),
    (M::AttackedClearedOnRemoval, "attacked-cleared-on-removal"),
    (M::DamageStepKeptWithoutAttackers, "damage-step-kept-without-attackers"),
    (M::DeclaredAttackerPaysNothing, "declared-attacker-pays-nothing"),
    (M::DeclaredAttackerAlwaysTapsOthers, "declared-attacker-always-taps-others"),
    (M::AttackCostJudgeUnread, "attack-cost-judge-unread"),
    (M::AttackCostInDoubtHides, "attack-cost-in-doubt-hides"),
    (M::AttackCostJudgedBeforeTheTap, "attack-cost-judged-before-the-tap"),
    (M::AttackCostNothingTurnsOn, "attack-cost-nothing-turns-on"),
    (M::AttackCostUntappedCountInDoubt, "attack-cost-untapped-count-in-doubt"),
    (M::AttackCostSizeInDoubt, "attack-cost-size-in-doubt"),
    (M::AttackCostOwnTapsUnread, "attack-cost-own-taps-unread"),
    (M::AttackCostKeepsTheHand, "attack-cost-keeps-the-hand"),
    (M::LeavingWithItsOwnerUnheard, "leaving-with-its-owner-is-unheard"),
    (M::PhasedOutLeavingHeard, "phased-out-leaving-with-its-owner-is-heard"),
    (M::CombatCheckAttachmentsUnread, "combat-check-attachments-unread"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (a replaced fixture's rows, kept).
pub const ALL: &[(M, &[&str])] = &[
    (M::UpkeepReadAsDraw, &["603.2b"]),
    (M::EnterReadAsDie, &["603.6"]),
    (M::DelayedControllerWrong, &["603.7d", "603.3a"]),
    (M::ReflexiveNeverMade, &["603.12"]),
    (M::ReflexiveOnce, &["603.12a"]),
    (M::EventGroupDropped, &["603.10"]),
    (M::TriggersWaitForNextStep, &["603.3"]),
    (M::AttackersStayUntapped, &["508.1f"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UnattachHeardOnlyOnLeave,
        &["603.10c"],
        &["an-equipment-unattached-on-battlefield-triggers"],
    ),
    (
        M::EntryTapLandsLate,
        &["603.6d"],
        &["enters-tapped-with-counters-is-static-text-not-a-trigger"],
    ),
    (
        M::TriggersOnlyAtCastingTime,
        &["603.2a"],
        &["a-damage-trigger-names-the-player-who-was-hit"],
    ),
    (
        M::AttackedThisTurnReadsDefender,
        &["508.1"],
        &["raid-on-a-real-card-makes-a-token-after-an-attack"],
    ),
    (
        M::TaxIgnoresWalkers,
        &["508.1g", "508.1h"],
        &["an-attack-tax-on-you-or-your-planeswalkers"],
    ),
    (
        M::DeclareCostNumberUnread,
        &["508.1h", "509.1d"],
        &[
            "a-real-cost-to-attack-counts-the-counters-on-the-attacker",
            "a-real-cost-to-attack-counts-the-basic-land-types-of-the-player-attacked",
            "a-real-cost-to-attack-counts-the-enchantments-of-the-player-attacked",
            "a-real-cost-to-attack-counts-its-own-counters-of-one-kind",
            "a-real-aura-s-cost-to-attack-counts-the-hand-of-its-controller",
            "a-real-cost-to-block-counts-the-blocker-s-counters",
        ],
    ),
    (
        M::DeclareCostOfEveryCreature,
        &["509.1d"],
        &["a-real-creature-pays-to-block-only-an-attacker-of-power-three"],
    ),
    (
        M::DeclareCostOfZeroIsNone,
        &["508.1d", "509.1c"],
        &[
            "nobody-has-to-attack-for-a-real-cost-of-zero",
            "nobody-has-to-block-for-a-real-cost-of-zero",
        ],
    ),
    (
        M::AttackOfferIgnoresTheTotal,
        &["508.1h"],
        &["mana-barred-from-nonartifact-spells-pays-an-attack-tax"],
    ),
    (
        M::AttackCondCountsAttackersOnly,
        &["508.1m"],
        &[
            "whenever-you-attack-while-total-power-is-eight-adds-a-counter-and-untaps",
            "whenever-you-attack-while-you-control-a-big-creature-draws",
        ],
    ),
    (
        M::AttackersPriorityToNext,
        &["508.2"],
        &["a-combat-gives-priority-in-every-step"],
    ),
    (
        M::AttackBatchObservesFirstOnly,
        &["508.2a"],
        &["an-attack-trigger-fires-once-per-declared-attacker"],
    ),
    (
        M::AttackWatchReadsDefendingSeat,
        &["508.3"],
        &["a-player-attacking-triggers-the-watchers-of-their-creatures"],
    ),
    (
        M::AttackAPlayerOncePerAttacker,
        &["508.3e"],
        &[
            "an-attack-trigger-fires-once-for-each-player-attacked",
            "whenever-you-attack-a-player-triggers-per-player",
        ],
    ),
    (
        M::LastEnterAttackingWins,
        &["508.4e"],
        &["two-enter-attacking-effects-keep-their-own-choice"],
    ),
    (
        M::AttackedClearedOnRemoval,
        &["508.7a", "508.6", "608.2i"],
        &["a-creature-that-attacked-you-still-did-after-it-left-combat"],
    ),
    (
        M::DamageStepKeptWithoutAttackers,
        &["508.8"],
        &[
            "no-attackers-skips-to-end-of-combat",
            "a-real-combat-without-attackers-skips-to-end-of-combat",
        ],
    ),
    (
        M::DeclaredAttackerPaysNothing,
        &["508.1i", "508.1k", "605.3a"],
        &[
            "an-attacker-pays-its-attack-cost-by-sacrificing-itself-for-mana",
            "an-attacker-is-sacrificed-to-another-source-to-pay-its-attack-cost",
            "a-lone-attacker-is-its-own-mana-for-a-real-attack-tax",
        ],
    ),
    (
        M::DeclaredAttackerAlwaysTapsOthers,
        &["605.3a"],
        &["two-attackers-are-paid-for-by-three-creatures-one-attacker-could-tap"],
    ),
    (
        M::AttackCostJudgeUnread,
        &["605.3a"],
        &["an-attack-is-offered-when-one-land-and-two-other-creatures-pay-for-it"],
    ),
    (
        M::AttackCostInDoubtHides,
        &["605.3a", "508.1k"],
        &["an-attacker-that-makes-five-colours-of-mana-pays-for-two-attacks-and-not-three"],
    ),
    (
        M::AttackCostJudgedBeforeTheTap,
        &["605.3a"],
        &[
            "an-attack-is-not-offered-when-tapping-the-attacker-turns-a-source-off",
            "an-attack-is-not-offered-when-its-tap-turns-a-source-off",
            "an-attack-is-offered-when-its-tap-turns-a-source-on",
            "an-attack-is-offered-when-a-source-counts-its-tapped-attacker",
            "an-attack-is-offered-when-a-source-can-sacrifice-the-tapped-attacker",
            "a-sacrifice-of-an-untapped-creature-does-not-take-the-attacker",
        ],
    ),
    (
        M::AttackCostNothingTurnsOn,
        &["605.3a"],
        &["an-attack-is-offered-when-a-land-tapped-for-its-cost-turns-a-source-on"],
    ),
    (
        M::AttackCostUntappedCountInDoubt,
        &["605.3b"],
        &["an-attack-is-not-offered-when-its-tap-takes-from-a-counted-size"],
    ),
    (
        M::AttackCostSizeInDoubt,
        &["605.3b"],
        &["an-attack-is-not-offered-when-its-tap-ends-the-power-its-mana-counts"],
    ),
    (
        M::AttackCostOwnTapsUnread,
        &["605.3a"],
        &["an-attack-is-offered-when-only-its-land-turns-a-source-on"],
    ),
    (
        M::AttackCostKeepsTheHand,
        &["605.3a"],
        &["an-attack-cost-is-paid-with-the-last-hand-card"],
    ),
    (
        M::LeavingWithItsOwnerUnheard,
        &["603.6c"],
        &[
            "a-permanent-that-leaves-the-game-with-its-owner-leaves-the-battlefield",
            "a-watcher-that-leaves-the-game-beside-what-it-watches-still-hears-it",
        ],
    ),
    (
        M::PhasedOutLeavingHeard,
        &["603.6c"],
        &["a-permanent-phased-out-as-its-owner-leaves-the-game-is-not-heard"],
    ),
    (
        M::CombatCheckAttachmentsUnread,
        &["509.1b"],
        &["a-creature-with-an-aura-on-it-may-not-block-what-enchanted-creatures-cannot-block"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UpkeepReadAsDraw, "gx-view::trig_index"),
    (M::EnterReadAsDie, "gx-view::trig_index"),
    (M::DelayedControllerWrong, "gx-core::exec"),
    (M::ReflexiveNeverMade, "gx-core::exec"),
    (M::ReflexiveOnce, "gx-core::exec"),
    (M::UnattachHeardOnlyOnLeave, "gx-view::trig_index"),
    (M::EventGroupDropped, "gx-core::control::resolve"),
    (M::EntryTapLandsLate, "gx-core::act::entering"),
    (M::TriggersWaitForNextStep, "gx-core::control::trigger"),
    (M::TriggersOnlyAtCastingTime, "gx-core::trigger"),
    (M::AttackedThisTurnReadsDefender, "gx-core::trigger::cond"),
    (M::AttackersStayUntapped, "gx-core::control::combat::attack_tap"),
    (M::TaxIgnoresWalkers, "gx-core::control::combat::checks"),
    (M::DeclareCostNumberUnread, "gx-core::control::combat::checks::costs"),
    (M::DeclareCostOfEveryCreature, "gx-core::control::combat::checks::costs"),
    (M::DeclareCostOfZeroIsNone, "gx-core::control::combat::checks::costs"),
    (M::AttackOfferIgnoresTheTotal, "gx-core::control::combat::afford"),
    (M::AttackCondCountsAttackersOnly, "gx-core::trigger::cond"),
    (M::AttackersPriorityToNext, "gx-core::control::combat"),
    (M::AttackBatchObservesFirstOnly, "gx-core::trigger::attack"),
    (M::AttackWatchReadsDefendingSeat, "gx-core::trigger::program"),
    (M::AttackAPlayerOncePerAttacker, "gx-core::trigger::attack"),
    (M::LastEnterAttackingWins, "gx-core::exec"),
    (M::AttackedClearedOnRemoval, "gx-core::control::combat::declared"),
    (M::DamageStepKeptWithoutAttackers, "gx-core::control::turn"),
    (M::DeclaredAttackerPaysNothing, "gx-core::control::combat::afford"),
    (M::DeclaredAttackerAlwaysTapsOthers, "gx-core::control::activate::bar"),
    (M::AttackCostJudgeUnread, "gx-core::control::combat::afford"),
    (M::AttackCostInDoubtHides, "gx-core::control::combat::afford"),
    (M::AttackCostJudgedBeforeTheTap, "gx-core::control::combat::afford::tapped"),
    (M::AttackCostNothingTurnsOn, "gx-core::control::question::steady::off"),
    (M::AttackCostUntappedCountInDoubt, "gx-core::control::question::steady::off"),
    (M::AttackCostSizeInDoubt, "gx-core::control::question::steady::off"),
    (M::AttackCostOwnTapsUnread, "gx-core::control::combat::afford"),
    (M::AttackCostKeepsTheHand, "gx-core::control::combat::afford"),
    (M::LeavingWithItsOwnerUnheard, "gx-core::trigger::observe"),
    (M::PhasedOutLeavingHeard, "gx-core::trigger::observe"),
    (M::CombatCheckAttachmentsUnread, "gx-core::control::combat"),
];
