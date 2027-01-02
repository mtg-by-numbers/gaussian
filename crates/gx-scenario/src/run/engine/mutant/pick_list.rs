// group: PickList + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pick_list`: wrong engines of the pick lists
//! devour and amplify ask (CR 702.82a, 702.38a; #4969), engine points in
//! `gx-core::control::replace::entry::devour` and the modules it calls (`POINTS`). Debug builds only.

group! {
    PickList;
    /// Counters once, not for each pick (wrong, CR 702.82a, 702.38a).
    PickCountersFlat,
    /// The creatures picked are not sacrificed (wrong, CR 702.82a).
    DevourSacrificeSkipped,
    /// Any card of the hand is offered (wrong, CR 702.38a).
    AmplifyOffersAnyCard,
    /// A creature sacrificed for one permanent is offered again for the next (wrong, CR 614.13a).
    DevourTakesACreatureTwice,
    /// The creatures picked are sacrificed though the permanent left with its owner (wrong, CR 800.4a).
    DevourSacrificesForACreatureThatLeft,
    /// What enters as a copy is asked, and gets its counters, by its own printed card (wrong,
    /// CR 707.2, 614.12).
    EntryChoiceReadsPrintedFace,
    /// A creature chosen for devour that left the game with its owner still gives its counters
    /// (wrong, CR 702.82a, 800.4a).
    DevourCountsACreatureThatLeft,
    /// The copy exceptions made with a token are not read as it enters (wrong, CR 702.38a, 614.12, 707.9b).
    EntryReadsNoNewException,
    /// A token made in place of an exile is made though a player left and nothing was exiled (wrong,
    /// CR 614.6, 800.4a).
    TokenForAMoveThatIsGone,
    /// Of two exceptions made together with a copy, only the last is read as it enters (wrong, CR 707.9b, 614.12).
    EntryReadsOneNewException,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PickCountersFlat, "devour-counters-flat"),
    (M::DevourSacrificeSkipped, "devour-sacrifice-skipped"),
    (M::AmplifyOffersAnyCard, "amplify-offers-any-card"),
    (M::DevourTakesACreatureTwice, "devour-takes-a-creature-twice"),
    (
        M::DevourSacrificesForACreatureThatLeft,
        "devour-sacrifices-for-a-creature-that-left",
    ),
    (
        M::EntryChoiceReadsPrintedFace,
        "entry-choice-reads-printed-face",
    ),
    (
        M::DevourCountsACreatureThatLeft,
        "devour-counts-a-creature-that-left",
    ),
    (
        M::EntryReadsNoNewException,
        "entry-reads-no-new-exception",
    ),
    (M::TokenForAMoveThatIsGone, "token-for-a-move-that-is-gone"),
    (
        M::EntryReadsOneNewException,
        "entry-reads-one-new-exception",
    ),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PickCountersFlat,
        &["702.82a", "702.38a"],
        &[
            "devour-sacrifices-picked-creatures-for-counters",
            "amplify-reveals-cards-that-share-a-creature-type",
        ],
    ),
    (
        M::DevourSacrificeSkipped,
        &["702.82a"],
        &["devour-sacrifices-picked-creatures-for-counters"],
    ),
    (
        M::AmplifyOffersAnyCard,
        &["702.38a"],
        &["amplify-reveals-cards-that-share-a-creature-type"],
    ),
    (
        M::DevourTakesACreatureTwice,
        &["614.13a"],
        &[
            "a-creature-sacrificed-for-one-permanent-is-no-choice-for-the-next",
            "a-permanent-that-devours-takes-nothing-when-every-creature-is-taken",
        ],
    ),
    (
        M::DevourSacrificesForACreatureThatLeft,
        &["800.4"],
        &[
            "a-creature-is-not-sacrificed-for-one-that-leaves-with-its-owner",
            "a-creature-taken-for-one-that-leaves-is-a-choice-for-the-next",
            "a-creature-that-would-be-exiled-instead-is-kept-when-the-one-it-is-sacrificed-for-leaves",
        ],
    ),
    (
        M::EntryChoiceReadsPrintedFace,
        &["707.5", "614.12"],
        &[
            "a-copy-of-a-creature-that-devours-gets-its-counters",
            "a-copy-of-a-creature-with-amplify-reveals-cards-of-the-copied-type",
            "a-copy-of-a-creature-with-tribute-gets-its-counters",
            "a-copy-of-a-saga-with-read-ahead-chooses-one-of-its-chapters",
        ],
    ),
    (
        M::DevourCountsACreatureThatLeft,
        &["702.82a", "800.4"],
        &[
            "a-creature-that-left-with-its-owner-is-not-devoured",
            "a-permanent-whose-only-devoured-creature-left-gets-no-counter",
            "a-creature-that-left-while-a-token-was-ordered-is-not-devoured",
        ],
    ),
    (
        M::EntryReadsNoNewException,
        &["614.12", "702.38a", "707.9b"],
        &[
            "a-token-with-an-added-creature-type-reveals-a-card-of-that-type",
            "a-new-token-with-an-added-creature-type-gets-the-counter-given-to-that-type",
        ],
    ),
    (
        M::TokenForAMoveThatIsGone,
        &["614.6", "800.4"],
        &[
            "no-token-is-made-for-a-sacrifice-undone-while-a-colour-is-asked",
            "no-token-is-made-for-a-creature-that-leaves-with-its-owner-before-it-is-exiled",
            "tokens-added-for-each-of-two-deaths-go-with-the-death-of-the-player-who-leaves",
            "no-token-is-made-for-damage-prevented-to-a-player-who-leaves",
        ],
    ),
    (
        M::EntryReadsOneNewException,
        &["614.12", "707.9b"],
        &["a-copy-with-an-exception-of-a-copy-of-a-double-faced-card-gets-the-counter-of-an-entering-effect"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PickCountersFlat, "gx-core::control::replace::entry::devour"),
    (M::DevourSacrificeSkipped, "gx-core::control::replace::entry::devour"),
    (M::AmplifyOffersAnyCard, "gx-core::control::replace::entry::devour"),
    (M::DevourTakesACreatureTwice, "gx-core::control::replace::entry::devour"),
    (
        M::DevourSacrificesForACreatureThatLeft,
        "gx-core::control::replace",
    ),
    (
        M::EntryChoiceReadsPrintedFace,
        "gx-core::act::entering::copying",
    ),
    (
        M::DevourCountsACreatureThatLeft,
        "gx-core::control::replace::entry::devour",
    ),
    (
        M::EntryReadsNoNewException,
        "gx-core::act::entering::exceptions",
    ),
    (M::TokenForAMoveThatIsGone, "gx-core::replace::rider"),
    (
        M::EntryReadsOneNewException,
        "gx-core::act::entering::exceptions",
    ),
];
