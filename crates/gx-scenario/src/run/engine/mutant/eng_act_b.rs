//! `gx-scenario::run::engine::mutant::eng_act_b`: engine points for keyword
//! actions (CR 701.27b), abilities worked from a graveyard or a hand (CR 113.6b, 113.6j) and
//! granted activated abilities, mana abilities among them (CR 113.10a, 602.2,
//! 605.1a). A variant is a one-line wrong branch in the engine
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only. To add one: a variant, a `POINTS` row, a
//! `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    EngActB;
    /// The "turned face up" trigger bucket also listens for a face change, so
    /// a transform wakes a watcher of permanents turned face up (CR 701.27b).
    FaceUpHearsSetFace,
    /// An ability that works from a graveyard also works from a hand or the
    /// battlefield (wrong, CR 113.6b).
    GraveyardAbilityAnywhere,
    /// A permanent's granted activated abilities are left out of its
    /// activation sets, so no one may activate them (CR 113.10a, 602.2).
    GrantedAbilityIgnored,
    /// The mana scans read a permanent's printed abilities only, so a
    /// granted mana ability adds nothing to what its controller could pay
    /// (CR 113.10a, 605.1a).
    GrantedManaAbilityIgnored,
    /// An ability whose cost discards its card is read as a battlefield
    /// ability, so it is not offered from the hand where that cost can be
    /// paid (wrong, CR 113.6j).
    HandAbilityBattlefieldOnly,
    /// "A card with reinforce" is read only for a card in a hand, so one in a
    /// library, graveyard or on the battlefield has none, and "a card with
    /// cycling" for none (wrong, CR 702.29b, 702.77b).
    PrintedAbilityHandOnly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FaceUpHearsSetFace, "face-up-hears-set-face"),
    (M::GraveyardAbilityAnywhere, "graveyard-ability-anywhere"),
    (M::GrantedAbilityIgnored, "granted-ability-ignored"),
    (M::GrantedManaAbilityIgnored, "granted-mana-ability-ignored"),
    (M::HandAbilityBattlefieldOnly, "hand-ability-battlefield-only"),
    (M::PrintedAbilityHandOnly, "printed-ability-hand-only"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FaceUpHearsSetFace,
        &["701.27b"],
        &["a-turned-face-up-watcher-ignores-a-transform"],
    ),
    (
        M::FaceUpHearsSetFace,
        &["701.28b"],
        &["a-turned-face-up-watcher-ignores-a-convert"],
    ),
    (
        M::GraveyardAbilityAnywhere,
        &["113.6b"],
        &[
            "a-real-unearth-card-returns-from-the-graveyard-for-one-turn",
            "a-real-graveyard-ability-works-only-from-its-owners-graveyard",
            "a-real-ability-activated-only-from-your-graveyard",
        ],
    ),
    (
        M::GrantedAbilityIgnored,
        &["113.10a"],
        &[
            "a-real-aura-grants-an-ability-its-creatures-controller-activates",
            "a-real-spell-grants-an-ability-until-end-of-turn",
            "a-real-granted-ability-and-a-later-loss-of-all-abilities",
        ],
    ),
    (
        M::GrantedManaAbilityIgnored,
        &["113.10a"],
        &[
            "a-real-static-grants-lands-a-mana-ability-that-pays",
            "a-real-granted-mana-ability-on-a-creature-waits-out-sickness",
            "a-real-spell-grants-lands-a-mana-ability-until-end-of-turn",
            "a-real-aura-makes-a-land-with-only-its-granted-mana-ability",
        ],
    ),
    (
        M::GraveyardAbilityAnywhere,
        &["113.6m"],
        &["a-real-graveyard-ability-works-only-from-its-owners-graveyard"],
    ),
    (
        M::HandAbilityBattlefieldOnly,
        &["113.6j", "113.6b"],
        &[
            "a-real-discard-this-card-ability-works-only-from-a-hand",
            "a-real-land-is-put-from-the-hand-for-a-returned-creature",
        ],
    ),
    (
        M::HandAbilityBattlefieldOnly,
        &["702.29"],
        &["cycling-works-only-from-a-hand"],
    ),
    (
        M::PrintedAbilityHandOnly,
        &["702.29b"],
        &[
            "a-library-search-finds-a-card-with-cycling",
            "a-card-with-cycling-is-counted-in-every-zone",
        ],
    ),
    (
        M::PrintedAbilityHandOnly,
        &["702.77", "702.77b"],
        &[
            "a-library-search-finds-a-card-with-reinforce",
            "a-card-with-reinforce-is-counted-in-every-zone",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FaceUpHearsSetFace, "gx-view::trig_index"),
    (
        M::GraveyardAbilityAnywhere,
        "gx-core::control::activate::hand",
    ),
    (M::GrantedAbilityIgnored, "gx-view::act_sets"),
    (
        M::GrantedManaAbilityIgnored,
        "gx-core::control::activate::plain",
    ),
    (M::HandAbilityBattlefieldOnly, "gx-core::control::activate::hand"),
    (M::PrintedAbilityHandOnly, "gx-view::chars::subtype"),
];
