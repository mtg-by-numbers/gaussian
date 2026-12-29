//! `gx-scenario::run::engine::mutant::m1_l25`: the wrong engines of the
//! M1L-25, FILT-13 and FILT-14 lanes (a filter that counts counters, CR
//! 122.1). Each is a one-line wrong branch in `gx-view`'s
//! `sba_cand::counter::filter_count` or `chars::scope` behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine
//! points"), compiled in a debug build only.

use super::hooks::Hooks;

group! {
    M1L25;
    /// A filter that names one counter kind counts every counter on the
    /// object: a creature with only a stun counter has "a +1/+1 counter on
    /// it" (CR 122.1).
    CounterCountIgnoresKind,
    /// A filter that names no kind ("a counter on it") counts only +1/+1
    /// counters, not counters of every kind (CR 122.1).
    CounterAnyReadsPlusOneOnly,
    /// A static's scope reads no counters on its members: "creatures you
    /// control with a +1/+1 counter" reaches none (CR 611.3a, 122.1).
    StaticScopeCountersUnread,
    /// A static's scope does not count an object with every creature type
    /// as of the source's chosen creature type (CR 205.3m, 607.2).
    StaticChosenTypeAllTypesUnseen,
    /// A static whose scope names the stack or a graveyard tests only the
    /// battlefield, so a spell or a card that moves there is never walked
    /// against it (CR 611.3a, 113.6).
    StaticZoneScopeBattlefieldOnly,
    /// A walk that widens leaves out the graveyards and the stack: what a static gives there stays
    /// when its source loses its abilities or its condition ends (CR 611.3a, 613.8a).
    ZoneScopeNotWalkedAgain,
    /// A static whose scope names every zone but the battlefield leaves out the cards of libraries and
    /// hands (CR 109.2a, 400.2).
    ZoneScopeSkipsHiddenCards,
    /// A card that moves between zones off the battlefield is walked alone, so a static that names its zone
    /// is gone once its source has lost its abilities, though it applies in an earlier layer (CR 613.6).
    ZoneScopeForgetsTheLostSource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CounterCountIgnoresKind, "counter-count-ignores-kind"),
    (M::CounterAnyReadsPlusOneOnly, "counter-any-reads-plus-one-only"),
    (M::StaticScopeCountersUnread, "static-scope-counters-unread"),
    (M::StaticChosenTypeAllTypesUnseen, "static-chosen-type-all-types-unseen"),
    (M::StaticZoneScopeBattlefieldOnly, "static-zone-scope-battlefield-only"),
    (M::ZoneScopeNotWalkedAgain, "zone-scope-not-walked-again"),
    (M::ZoneScopeSkipsHiddenCards, "zone-scope-skips-hidden-cards"),
    (M::ZoneScopeForgetsTheLostSource, "zone-scope-forgets-the-lost-source"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CounterCountIgnoresKind,
        &["122.1a"],
        &["a-target-filter-reads-plus-one-counters"],
    ),
    (
        M::CounterAnyReadsPlusOneOnly,
        &["122.1a"],
        &[
            "a-target-filter-reads-a-counter-of-any-kind",
            "a-sweep-spares-a-creature-with-a-counter",
        ],
    ),
    (
        M::StaticScopeCountersUnread,
        &["611.3a"],
        &[
            "a-static-reaches-creatures-with-counters",
            "a-real-horror-makes-creatures-with-its-counters-small",
        ],
    ),
    (
        M::StaticChosenTypeAllTypesUnseen,
        &["607.2"],
        &["an-all-types-creature-gets-the-chosen-type-lords-bonus"],
    ),
    (
        M::StaticZoneScopeBattlefieldOnly,
        &["611.3a"],
        &[
            "a-static-scope-reaches-spells-on-the-stack",
            "a-static-scope-reaches-creature-cards-in-its-controllers-graveyard",
        ],
    ),
    (
        M::ZoneScopeNotWalkedAgain,
        &["611.3a"],
        &[
            "a-real-giver-of-unearth-that-loses-its-abilities-to-a-newer-effect-gives-none",
            "a-real-giver-of-lifelink-to-spells-that-loses-its-abilities-gives-none",
            "a-real-given-flashback-for-your-turn-begins-with-that-turn",
        ],
    ),
    (
        M::ZoneScopeSkipsHiddenCards,
        &["205.3b", "109.3"],
        &[
            "a-real-search-for-a-goblin-finds-a-creature-card-made-one-in-the-library",
            "a-real-dye-makes-every-card-and-spell-blue-in-every-zone",
        ],
    ),
    (
        M::ZoneScopeForgetsTheLostSource,
        &["205.3b"],
        &[
            "a-real-giver-of-a-type-that-lost-its-abilities-still-gives-it-to-a-card-as-it-is-cast",
            "a-real-giver-of-a-type-that-lost-its-abilities-still-lets-a-land-pay-for-that-type",
            "a-real-giver-of-a-type-to-a-graveyard-that-lost-its-abilities-still-gives-it-to-a-card-put-there",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CounterCountIgnoresKind, "gx-view::sba_cand::counter"),
    (M::CounterAnyReadsPlusOneOnly, "gx-view::sba_cand::counter"),
    (M::StaticScopeCountersUnread, "gx-view::chars::scope"),
    (M::StaticChosenTypeAllTypesUnseen, "gx-view::chars::scope"),
    (M::StaticZoneScopeBattlefieldOnly, "gx-view::chars::scope"),
    (M::ZoneScopeNotWalkedAgain, "gx-view::chars::seed"),
    (M::ZoneScopeSkipsHiddenCards, "gx-view::chars::scope"),
    (M::ZoneScopeForgetsTheLostSource, "gx-view::chars::seed"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the point is read in the engine, no hook runs.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
