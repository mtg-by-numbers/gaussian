// group: Rules1xxB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_scn_1xx_b`: engine points for
//! CR 113 to 120 ids a neighbour's rule-wide kill used to credit (emblems,
//! removed abilities, targets, special actions, optional costs, damage). A
//! variant is a one-line wrong branch behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    Rules1xxB;
    /// An emblem's static ability works on the battlefield only (wrong, CR 113.6p).
    EmblemStaticBattlefieldOnly,
    /// An effect that removes all abilities removes one instance (wrong, CR 113.10b).
    RemoveAllOneInstance,
    /// An ability granted after all were removed is lost (wrong, CR 113.10c).
    LaterGrantLost,
    /// An emblem goes to the next seat, not the player named (wrong, CR 114.2).
    EmblemToNextSeat,
    /// "Targets" needs every chosen target to fit (wrong, CR 115.9b).
    TargetsAnyNeedsEvery,
    /// "Targets only" needs one chosen target to fit (wrong, CR 115.9c).
    TargetsOnlyNeedsOne,
    /// A sweeper skips a creature with shroud as if it targeted (wrong, CR 115.10a).
    ForEachSparesShroud,
    /// A land is offered in any step of the turn (wrong, CR 116.2a).
    LandPlayInAnyStep,
    /// A land is offered over a spell on the stack (wrong, CR 116.2a).
    LandPlayOverASpell,
    /// A face-down creature turns up only on an empty stack (wrong, CR 117.1c).
    FaceUpNeedsEmptyStack,
    /// A kicker that can be paid is paid, however the caster answers (wrong, CR 118.8b).
    KickerPaidUnasked,
    /// Damage is marked on any permanent (wrong, CR 120.1a).
    DamageMarksAnyPermanent,
    /// Damage to a creature is dealt as -1/-1 counters (wrong, CR 120.3e).
    DamageDealtAsCounters,
    /// Combat damage by a toxic source loses no life (wrong, CR 120.3g).
    ToxicDamageLosesNoLife,
    /// Damage to a battle leaves its defense counters (wrong, CR 120.3h).
    BattleDamageKeepsDefense,
    /// No object of the command zone is a source of damage (wrong, CR 120.7).
    SourcePickNoCommandZone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EmblemStaticBattlefieldOnly, "emblem-static-battlefield-only"),
    (M::RemoveAllOneInstance, "remove-all-removes-one-instance"),
    (M::LaterGrantLost, "later-grant-lost"),
    (M::EmblemToNextSeat, "emblem-to-next-seat"),
    (M::TargetsAnyNeedsEvery, "targets-any-needs-every-target"),
    (M::TargetsOnlyNeedsOne, "targets-only-needs-one-target"),
    (M::ForEachSparesShroud, "for-each-spares-shroud"),
    (M::LandPlayInAnyStep, "land-play-in-any-step"),
    (M::LandPlayOverASpell, "land-play-over-a-spell"),
    (M::FaceUpNeedsEmptyStack, "face-up-needs-an-empty-stack"),
    (M::KickerPaidUnasked, "kicker-paid-unasked"),
    (M::DamageMarksAnyPermanent, "damage-marks-any-permanent"),
    (M::DamageDealtAsCounters, "damage-dealt-as-counters"),
    (M::ToxicDamageLosesNoLife, "toxic-damage-loses-no-life"),
    (M::BattleDamageKeepsDefense, "battle-damage-keeps-defense"),
    (M::SourcePickNoCommandZone, "source-pick-no-command-zone"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EmblemStaticBattlefieldOnly,
        &["113.6p"],
        &["an-emblems-static-ability-works-in-the-command-zone"],
    ),
    (
        M::RemoveAllOneInstance,
        &["113.10b"],
        &["an-effect-removes-the-abilities-a-later-one-grants"],
    ),
    (
        M::LaterGrantLost,
        &["113.10c"],
        &["an-effect-removes-the-abilities-a-later-one-grants"],
    ),
    (
        M::EmblemToNextSeat,
        &["114.2"],
        &["an-effect-gives-its-controller-an-emblem"],
    ),
    (
        M::TargetsAnyNeedsEvery,
        &["115.9b"],
        &["a-spell-checks-what-its-targets-are"],
    ),
    (
        M::TargetsOnlyNeedsOne,
        &["115.9c"],
        &["a-spell-checks-what-its-targets-are"],
    ),
    (
        M::ForEachSparesShroud,
        &["115.10a"],
        &["an-untargeted-spell-affects-a-shroud-creature"],
    ),
    (
        M::LandPlayInAnyStep,
        &["116.2a"],
        &["no-land-outside-a-main-phase"],
    ),
    (
        M::LandPlayOverASpell,
        &["116.2a"],
        &["no-land-while-a-spell-is-on-the-stack"],
    ),
    (
        M::FaceUpNeedsEmptyStack,
        &["117.1c"],
        &["a-face-down-creature-turns-up-at-any-priority"],
    ),
    (
        M::KickerPaidUnasked,
        &["118.8b"],
        &["kicker-optional-additional-cost"],
    ),
    (
        M::DamageMarksAnyPermanent,
        &["120.1a"],
        &["damage-reaches-only-battle-creature-planeswalker-player"],
    ),
    (
        M::DamageDealtAsCounters,
        &["120.3e"],
        &["damage-results-by-recipient"],
    ),
    (
        M::ToxicDamageLosesNoLife,
        &["120.3g"],
        &["toxic-gives-poison-with-combat-damage-to-a-player"],
    ),
    (
        M::BattleDamageKeepsDefense,
        &["120.3h"],
        &["a-battle-is-attacked-and-loses-defense"],
    ),
    (
        M::SourcePickNoCommandZone,
        &["120.7"],
        &["a-source-of-damage-may-be-an-object-of-the-command-zone"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EmblemStaticBattlefieldOnly, "gx-view::emblem"),
    (M::RemoveAllOneInstance, "gx-view::chars"),
    (M::LaterGrantLost, "gx-view::ce"),
    (M::EmblemToNextSeat, "gx-core::exec"),
    (M::TargetsAnyNeedsEvery, "gx-core::trigger::cond::targets"),
    (M::TargetsOnlyNeedsOne, "gx-core::trigger::cond::targets"),
    (M::ForEachSparesShroud, "gx-core::exec"),
    (M::LandPlayInAnyStep, "gx-core::legal"),
    (M::LandPlayOverASpell, "gx-core::legal"),
    (M::FaceUpNeedsEmptyStack, "gx-core::legal"),
    (M::KickerPaidUnasked, "gx-core::control::cast"),
    (M::DamageMarksAnyPermanent, "gx-core::target"),
    (M::DamageDealtAsCounters, "gx-core::act"),
    (M::ToxicDamageLosesNoLife, "gx-core::act"),
    (M::BattleDamageKeepsDefense, "gx-core::act"),
    (M::SourcePickNoCommandZone, "gx-core::control::choose"),
];
