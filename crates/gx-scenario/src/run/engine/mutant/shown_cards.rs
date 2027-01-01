// group: ShownCards + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::shown_cards`: the wrong engines of players who play with cards
//! revealed (CR 401.5, 402.3, 701.20a), and of permissions under a condition (CR 611.3a). An engine point is a one-line wrong branch in
//! `gx-core::control::cast::origin::top_permit::look` or `gx-core::control::player_rules`,
//! behind `gx_state::mutant::on("name")`
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    ShownCards;
    /// A revealed card is seen by its owner alone (wrong, CR 701.20a).
    OwnerAlone,
    /// Only the cards of the source's controller are shown, whoever the rule names (wrong, CR 402.3).
    ControllersOnly,
    /// A rule about a player is there although its condition does not hold (wrong, CR 611.3a).
    PermitConditionIgnored,
    /// A list full of permissions whose conditions do not hold has no room for one that does (wrong, CR 601.3).
    PermitsCutUnasked,
    /// A new top card of a library is seen only when a player gets priority, not at once (wrong, CR 401.5).
    TopSeenOnlyAtPriority,
    /// The next card is seen while the one above it is still being cast (wrong, CR 401.5).
    NextTopSeenDuringACast,
    /// Every player looks at the face-down creatures that one player may look at (wrong, CR 708.5).
    FaceDownLookedAtByAll,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OwnerAlone, "shown-cards-seen-by-their-owner-alone"),
    (M::ControllersOnly, "shown-cards-are-the-controllers"),
    (M::PermitConditionIgnored, "permit-condition-ignored"),
    (M::PermitsCutUnasked, "permits-cut-unasked"),
    (M::TopSeenOnlyAtPriority, "top-seen-only-at-priority"),
    (M::NextTopSeenDuringACast, "next-top-seen-during-a-cast"),
    (M::FaceDownLookedAtByAll, "face-down-looked-at-by-all"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OwnerAlone,
        &["401.5", "402.3"],
        &[
            "a-real-top-card-played-revealed-hides-the-next-one-until-the-cast-is-over",
            "a-real-revealed-top-card-follows-the-new-controller-of-its-source",
            "a-real-top-card-shown-by-two-sources-is-shown-until-both-are-gone",
            "a-real-static-shows-the-hands-of-its-controllers-opponents-while-it-lasts",
            "a-real-hand-of-every-player-is-shown-by-either-of-two-sources",
        ],
    ),
    (
        M::ControllersOnly,
        &["402.3"],
        &[
            "a-real-static-shows-the-hands-of-its-controllers-opponents-while-it-lasts",
            "a-real-hand-of-every-player-is-shown-by-either-of-two-sources",
        ],
    ),
    (
        M::PermitsCutUnasked,
        &["611.3a"],
        &[
            "a-real-permission-holds-beside-many-whose-conditions-do-not",
            "a-real-land-permission-holds-beside-many-of-the-same-kind",
        ],
    ),
    (
        M::TopSeenOnlyAtPriority,
        &["401.5"],
        &[
            "a-real-new-top-card-played-revealed-is-seen-before-the-discard",
            "a-real-new-top-card-its-owner-may-look-at-is-seen-before-the-discard",
            "a-real-top-card-played-revealed-is-seen-by-all-as-its-owner-scries",
            "a-real-top-card-of-a-library-shuffled-in-a-resolution-is-seen-at-once",
        ],
    ),
    (
        M::NextTopSeenDuringACast,
        &["401.5"],
        &["a-real-top-card-played-revealed-hides-the-next-one-until-the-cast-is-over"],
    ),
    (
        M::FaceDownLookedAtByAll,
        &["708.5"],
        &[
            "a-real-artifact-shows-the-top-card-and-the-face-down-creatures-of-others",
            "a-real-golem-shows-its-controller-the-face-down-creatures-of-others",
            "two-real-permanents-show-face-down-creatures-to-two-players",
            "a-real-activated-ability-lets-you-look-at-others-face-down-creatures-until-end-of-turn",
        ],
    ),
    (
        M::PermitConditionIgnored,
        &["611.3a"],
        &[
            "a-real-creature-lets-its-player-play-what-it-exiled-only-in-a-turn-of-a-sacrifice",
            "a-real-enchantment-stops-land-plays-while-ten-lands-are-on-the-battlefield",
            "a-real-top-card-is-castable-only-after-its-permanent-attacked-this-turn",
            "a-real-top-card-is-castable-only-while-the-equipment-is-attached",
            "a-real-top-card-is-playable-only-while-the-reconfigured-creature-is-attached",
            "a-real-graveyard-is-not-playable-during-another-players-turn",
            "a-real-player-has-hexproof-only-during-their-own-turn",
            "a-real-player-has-hexproof-while-a-counter-is-on-its-source",
            "a-real-creature-lures-nobody-while-six-cards-are-in-the-graveyard",
            "a-real-equipped-creature-that-grew-can-be-blocked",
            "a-real-creature-blocks-one-more-only-while-its-controller-is-the-monarch",
            "a-real-copy-of-an-evader-asks-its-own-defending-player-as-blocks-are-declared",
            "a-real-player-casts-as-though-with-flash-only-while-the-source-is-tapped",
            "a-real-player-casts-as-though-with-flash-once-an-opponent-cast-a-spell",
            "a-real-player-has-an-additional-land-play-only-beside-another-elf",
            "a-real-life-floor-asks-its-condition-as-the-damage-is-dealt",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OwnerAlone, "gx-core::control::cast::origin"),
    (M::ControllersOnly, "gx-core::control::cast::origin"),
    (M::PermitConditionIgnored, "gx-core::control::cast::origin"),
    (M::PermitsCutUnasked, "gx-core::control::cast::origin"),
    (M::TopSeenOnlyAtPriority, "gx-core::control::cast::origin"),
    (M::NextTopSeenDuringACast, "gx-core::control::cast::origin"),
    (M::FaceDownLookedAtByAll, "gx-core::control::cast::origin"),
];
