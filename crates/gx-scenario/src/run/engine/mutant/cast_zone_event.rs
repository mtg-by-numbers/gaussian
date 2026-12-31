// group: CastZoneEvent + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cast_zone_event`: the engine point of a
//! trigger on a spell cast from a named zone and of a cost modifier over such spells (CR 601.2a,
//! 601.2f, 603.2, [`POINTS`]).

group! {
    CastZoneEvent;
    /// The event's cast zone is not tested: a spell cast from anywhere passes
    /// "cast from exile" (wrong, CR 601.2a, 603.2).
    CastZoneOfEventIgnored,
    /// `EVENT_CAST_FROM` with `EVENT_CAST_CASTER_OWNS` checks the cast spell's
    /// owner against the trigger's controller instead of its caster (wrong, CR
    /// 601.2a, 108.3, 402.1).
    EventCastOwnerReadsTriggerController,
    /// `EVENT_CAST_FROM` ignores `cmp::NE` negation, so "from anywhere other
    /// than its caster's hand" tests positive hand casts (wrong, CR 601.2a).
    EventCastNegationIgnored,
    /// A cost modifier over spells cast from a zone holds for a spell cast from any zone:
    /// "cast from your graveyard" reduces a hand cast too (wrong, CR 601.2a, 601.2f).
    CastFromOfCostIgnored,
    /// A cost modifier that counts the caster's permanents of a type (granted affinity, CR
    /// 702.41a) counts every player's (wrong, CR 601.2f).
    GrantedAffinityCountsEveryController,
    /// A spell cast from another player's hand was cast from "your hand" (wrong, CR 109.5, 402.1).
    CastFromAnyHandIsYours,
    /// A static granting convoke or improvise is ignored (wrong, CR 702.51a).
    GrantedTapPayIgnored,
    /// A static granting convoke or improvise ignores its spell filter (wrong, CR 702.51a).
    GrantedTapPayAnySpell,
    /// A static granting convoke or improvise reaches every player's spells, not only its
    /// controller's (wrong, CR 702.51a, 613.1f).
    GrantedTapPayAnyController,
    /// A static granting delve is ignored (wrong, CR 702.66a).
    GrantedDelveIgnored,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CastZoneOfEventIgnored, "cast-zone-of-event-ignored"),
    (
        M::EventCastOwnerReadsTriggerController,
        "event-cast-owner-reads-trigger-controller",
    ),
    (M::EventCastNegationIgnored, "event-cast-negation-ignored"),
    (M::CastFromOfCostIgnored, "cast-from-of-cost-ignored"),
    (
        M::GrantedAffinityCountsEveryController,
        "granted-affinity-counts-every-controller",
    ),
    (M::CastFromAnyHandIsYours, "cast-from-any-hand-is-yours"),
    (M::GrantedTapPayIgnored, "granted-tap-pay-ignored"),
    (M::GrantedTapPayAnySpell, "granted-tap-pay-any-spell"),
    (M::GrantedTapPayAnyController, "granted-tap-pay-any-controller"),
    (M::GrantedDelveIgnored, "granted-delve-ignored"),
];

/// No mutation here is rule-wide: it applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const TAP_PAY_STEMS: &[&str] = &[
    "artifact-spells-you-cast-have-convoke-taps-creatures-for-artifacts-only",
    "a-real-creature-grants-convoke-to-noncreature-spells-cast-from-exile",
];

const IMPROVISE_STEMS: &[&str] = &[
    "nonartifact-spells-you-cast-have-improvise-taps-artifacts-for-generic",
    "noncreature-spells-you-cast-have-improvise-and-a-creature-spell-gets-none",
];

const IMPROVISE_OPPONENT_STEM: &[&str] =
    &["an-opponents-nonartifact-spell-gets-no-improvise-from-a-grant-you-control"];

const OPPONENT_STEM: &[&str] = &["an-opponents-artifact-spell-gets-no-convoke-from-a-grant-you-control"];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CastFromAnyHandIsYours,
        &["603.4"],
        &[
            "a-real-creature-cast-from-an-opponents-hand-gives-no-mana",
            "a-real-creature-cast-from-an-opponents-hand-destroys-nothing",
        ],
    ),
    (
        M::CastFromAnyHandIsYours,
        &["402.1"],
        &["a-real-creature-cast-from-an-opponents-hand-has-its-caster-lose"],
    ),
    (
        M::CastFromAnyHandIsYours,
        &["614.1c"],
        &["a-real-creature-cast-from-an-opponents-hand-enters-with-its-counters"],
    ),
    (
        M::CastFromAnyHandIsYours,
        &["702.88a"],
        &["a-real-rebound-spell-cast-from-an-opponents-hand-is-not-exiled"],
    ),
    (
        M::CastFromAnyHandIsYours,
        &["101.2"],
        &["a-real-ban-on-casts-from-outside-the-hand-covers-the-hand-of-another"],
    ),
    (
        M::CastZoneOfEventIgnored,
        &["601.2a"],
        &[
            "a-real-god-gives-rebound-to-its-players-instants-from-their-hand-alone",
            "a-real-cast-from-exile-trigger-hears-only-the-spell-cast-from-exile",
            "a-real-draw-on-a-cast-from-your-graveyard-hears-only-that-cast",
            "a-real-cast-from-hand-trigger-hears-hand-and-ignores-graveyard",
            "a-real-not-from-hand-cast-trigger-fires-on-flashback-and-ignores-hand",
            "a-real-not-from-hand-cast-trigger-fires-on-cascade-exile-cast",
            "an-opponent-cast-from-their-hand-trigger-checks-caster-ownership",
        ],
    ),
    (
        M::EventCastOwnerReadsTriggerController,
        &["601.2a"],
        &["an-opponent-cast-from-their-hand-trigger-checks-caster-ownership"],
    ),
    (
        M::EventCastNegationIgnored,
        &["601.2a"],
        &[
            "a-real-not-from-hand-cast-trigger-fires-on-flashback-and-ignores-hand",
            "a-real-not-from-hand-cast-trigger-fires-on-cascade-exile-cast",
            "an-opponent-cast-from-their-hand-trigger-checks-caster-ownership",
        ],
    ),
    (
        M::CastFromOfCostIgnored,
        &["601.2f"],
        &[
            "spells-cast-from-your-graveyard-cost-less-but-the-same-card-from-hand-does-not",
            "spells-cast-from-anywhere-other-than-hand-cost-less-from-graveyard-only",
        ],
    ),
    (
        M::GrantedAffinityCountsEveryController,
        &["601.2f"],
        &["spells-you-cast-have-affinity-for-artifacts-counts-only-your-artifacts"],
    ),
    (M::GrantedTapPayIgnored, &["702.51"], TAP_PAY_STEMS),
    (M::GrantedTapPayAnySpell, &["702.51"], TAP_PAY_STEMS),
    (M::GrantedTapPayAnyController, &["702.51"], OPPONENT_STEM),
    (M::GrantedTapPayIgnored, &["702.126c"], IMPROVISE_STEMS),
    (M::GrantedTapPayAnySpell, &["702.126c"], IMPROVISE_STEMS),
    (M::GrantedTapPayAnyController, &["702.126c"], IMPROVISE_OPPONENT_STEM),
    (
        M::GrantedDelveIgnored,
        &["702.66a"],
        &["a-real-dragon-grants-delve-to-your-spells-and-drains-mana-value"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CastZoneOfEventIgnored, "gx-core::trigger::cond"),
    (
        M::EventCastOwnerReadsTriggerController,
        "gx-core::trigger::cond",
    ),
    (M::EventCastNegationIgnored, "gx-core::trigger::cond"),
    (M::CastFromOfCostIgnored, "gx-core::control::cast::costmods"),
    (M::CastFromAnyHandIsYours, "gx-state::facts"),
    (
        M::GrantedAffinityCountsEveryController,
        "gx-core::control::cast::costmods",
    ),
    (
        M::GrantedTapPayIgnored,
        "gx-core::control::cast::convoke::grant",
    ),
    (
        M::GrantedTapPayAnySpell,
        "gx-core::control::cast::convoke::grant",
    ),
    (
        M::GrantedTapPayAnyController,
        "gx-core::control::cast::convoke::grant",
    ),
    (M::GrantedDelveIgnored, "gx-core::control::cast::costmods"),
];

/// The wrong-lowering toggle of a variant (none: an engine point).
pub const fn toggle(_m: M) -> Option<&'static str> {
    None
}
