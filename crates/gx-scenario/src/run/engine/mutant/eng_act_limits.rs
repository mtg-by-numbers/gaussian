// group: EngActLimits + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_act_limits`: wrong engines for "activate only if ..." where two
//! counts, every player or a lead is asked about (CR 602.5). Each variant turns on a cold
//! `gx_state::mutant::on` point in `gx-core`. Debug builds only.

group! {
    EngActLimits;
    /// Both of two counts of the turn must pass where one is enough.
    EitherNeedsBoth,
    /// "A player" is an opponent, never the activator.
    SomePlayerSkipsTheActivator,
    /// Any lead of an opponent is enough.
    LeadUnread,
    /// No completed dungeon is needed.
    DungeonUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EitherNeedsBoth, "act-either-needs-both"),
    (
        M::SomePlayerSkipsTheActivator,
        "act-some-player-skips-activator",
    ),
    (M::LeadUnread, "act-opponent-lead-unread"),
    (M::DungeonUnread, "act-dungeon-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const FOOD: &str = "a-real-ability-needs-three-cards-gone-from-the-graveyard-or-a-food-sacrificed";
const SCRIED: &str = "a-real-ability-in-a-graveyard-needs-its-player-to-have-scried-or-surveilled";
const LAND: &str = "a-real-land-turns-back-if-any-player-has-one-card-in-hand";
const LEAD: &str = "a-real-ability-needs-an-opponent-with-two-lands-more";
const DUNGEON: &str = "a-real-ability-needs-its-player-to-have-completed-a-dungeon";

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::EitherNeedsBoth, &["602.5"], &[FOOD, SCRIED]),
    (M::SomePlayerSkipsTheActivator, &["602.5"], &[LAND]),
    (M::LeadUnread, &["602.5"], &[LEAD]),
    (M::DungeonUnread, &["309.7"], &[DUNGEON]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::EitherNeedsBoth,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::SomePlayerSkipsTheActivator,
        "gx-core::control::activate::costs::requires",
    ),
    (M::LeadUnread, "gx-core::control::activate::costs::requires"),
    (
        M::DungeonUnread,
        "gx-core::control::activate::costs::requires",
    ),
];
