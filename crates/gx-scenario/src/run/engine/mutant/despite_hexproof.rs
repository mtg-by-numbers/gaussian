// group: DespiteHexproof + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::despite_hexproof`: wrong engines of "can be the targets of spells and
//! abilities you control as though they didn't have hexproof" (CR 609.4, 702.11b, 702.11c).

group! {
    DespiteHexproof;
    /// Hexproof keeps everybody off (wrong, CR 609.4).
    HexproofStands,
    /// The spells and abilities of every player have the rule (wrong, CR 109.5, 609.4).
    EverybodyTargetsPast,
    /// Shroud is passed over with hexproof (wrong, CR 609.4, 702.18a).
    ShroudGoesToo,
    /// A rule for everybody's spells and abilities is of its controller's alone (wrong, CR 609.4).
    RuleOfAllIsYours,
    /// Ward triggers though a permanent says it doesn't (wrong, CR 101.2, 603.2).
    SilencedWardTriggers,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HexproofStands, "despite-hexproof-unread"),
    (M::EverybodyTargetsPast, "despite-hexproof-for-everyone"),
    (M::ShroudGoesToo, "despite-hexproof-and-shroud"),
    (M::RuleOfAllIsYours, "despite-hexproof-of-all-is-yours"),
    (M::SilencedWardTriggers, "silenced-ward-triggers"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const ONE_TURN: &str = "a-real-land-lets-its-player-target-past-hexproof-until-end-of-turn";
const EVERYBODY: &str = "creatures-of-opponents-are-targeted-past-hexproof-by-every-player";
const SILENT: &str = "ward-abilities-of-opponents-creatures-dont-trigger";
const WALKER: &str = "a-real-planeswalker-lets-its-player-target-past-hexproof";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HexproofStands,
        &["609.4"],
        &[
            WALKER,
            ONE_TURN,
            "a-real-artifact-lets-its-player-target-creatures-past-hexproof-and-no-player",
            "a-real-spell-past-hexproof-finds-no-target-once-its-permanent-is-gone",
            "a-real-ward-triggers-on-a-target-chosen-past-hexproof",
        ],
    ),
    (M::EverybodyTargetsPast, &["609.4"], &[WALKER]),
    (M::ShroudGoesToo, &["609.4"], &[WALKER]),
    (M::RuleOfAllIsYours, &["609.4"], &[EVERYBODY]),
    (M::SilencedWardTriggers, &["702.21a"], &[SILENT]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HexproofStands, "gx-core::control::player_rules"),
    (M::EverybodyTargetsPast, "gx-core::control::player_rules"),
    (M::ShroudGoesToo, "gx-core::target"),
    (M::RuleOfAllIsYours, "gx-core::control::player_rules"),
    (M::SilencedWardTriggers, "gx-core::trigger::keyword"),
];
