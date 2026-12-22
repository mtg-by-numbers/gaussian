// group: CopyRunWord + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::copy_run_word`: the wrong engine of a copy's new
//! targets over a run word past eight places (CR 707.10, 707.10c, 601.2c;
//! `gx_core::control::cast::run`, #6457), over the places of one word (#6506), and over a
//! word lowered in the filter form, told from "another target" (#6522).

group! {
    CopyRunWord;
    /// New targets for a copy read its run as a cast would: an "X target" copy reaches
    /// none of its picks, and an "any number" copy walks its unchosen entries and offers
    /// `DONE` past the picks it holds (CR 707.10c).
    CopyRunPicksUnread,
    /// New targets for a copy stop at its eighth pick: the ninth pick is never asked
    /// again and keeps the original's target (CR 707.10c, 601.2c; #6691).
    CopyRunPicksStopAtEight,
    /// A copy's pick whose target is no longer legal may change to the last target a later
    /// pick could move to, so that pick (or the last of the chain it starts) is posed with
    /// no answer (CR 707.10c, 115.3; #6491).
    CopyPickStrandsLater,
    /// A copy whose word has fewer legal targets than places takes no new targets, though
    /// a place whose target is gone could take a spare legal one (CR 707.10c, 115.7; #6506).
    PlacesNeedEveryTarget,
    /// A copy's place whose target is no longer legal may take the last target a later
    /// place of its word could move to, so that place is posed with no answer (CR 707.10c,
    /// 115.3; #6506).
    PlaceStrandsLater,
    /// A copy's place of a word in the filter form (each later place "not the earlier
    /// target") may keep the target an earlier place of its word now names, so the word
    /// names one object twice (CR 115.3, 707.10c; #6522).
    FilterPlaceKeepsRepeat,
    /// "Another target" of the same spec is read as a later place of one word, so a copy
    /// whose first target took the second's object may not leave the second unchanged,
    /// though an unchanged target may stay even when illegal (CR 707.10c; #6522).
    AnotherTargetReadsAsWord,
    /// A copy with a place that has no legal object takes no new targets at all, though
    /// another place could be changed (CR 707.10c, 115.7d; #6781).
    GoneTargetBlocksTheRest,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopyRunPicksUnread, "copy-run-picks-unread"),
    (M::CopyRunPicksStopAtEight, "copy-run-picks-stop-at-eight"),
    (M::CopyPickStrandsLater, "copy-pick-strands-later"),
    (M::PlacesNeedEveryTarget, "copy-places-need-every-target"),
    (M::PlaceStrandsLater, "copy-place-strands-later"),
    (M::FilterPlaceKeepsRepeat, "copy-filter-place-keeps-repeat"),
    (M::AnotherTargetReadsAsWord, "copy-another-target-reads-as-word"),
    (M::GoneTargetBlocksTheRest, "copy-gone-target-blocks-the-rest"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CopyRunPicksUnread,
        &["707.10c"],
        &[
            "a-real-copy-of-a-nine-target-run-spell-takes-new-targets",
            "a-real-copy-of-an-x-target-spell-takes-new-targets-past-eight",
            "a-real-copy-of-a-modal-x-target-spell-takes-new-targets-past-its-mode-places",
        ],
    ),
    (
        M::CopyRunPicksStopAtEight,
        &["707.10c"],
        &["a-real-copy-of-an-x-target-spell-takes-new-targets-past-eight"],
    ),
    (
        M::CopyPickStrandsLater,
        &["707.10c"],
        &["a-real-copys-pick-keeps-a-gone-target-no-later-pick-could-replace"],
    ),
    (
        M::PlacesNeedEveryTarget,
        &["707.10c"],
        &["a-real-copy-of-a-six-target-spell-with-gone-targets-takes-a-spare-creature"],
    ),
    (
        M::PlaceStrandsLater,
        &["707.10c"],
        &[
            "a-real-copys-place-keeps-a-gone-target-no-later-place-could-replace",
            "a-real-copys-filter-place-keeps-a-gone-target-the-other-place-still-needs",
        ],
    ),
    (
        M::FilterPlaceKeepsRepeat,
        &["707.10c"],
        &["a-real-copys-second-place-may-not-keep-the-creature-its-first-place-took"],
    ),
    (
        M::AnotherTargetReadsAsWord,
        &["707.10c"],
        &["a-real-copys-another-target-may-keep-the-creature-the-first-target-took"],
    ),
    (
        M::GoneTargetBlocksTheRest,
        &["707.10c"],
        &[
            "a-copy-with-a-gone-first-target-may-still-change-the-second",
            "a-copy-with-a-gone-second-target-may-still-change-the-first",
            "a-copy-of-a-two-mode-spell-with-a-gone-target-may-still-change-the-other",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyRunPicksUnread, "gx-core::control::cast::run"),
    (M::CopyRunPicksStopAtEight, "gx-core::control::cast::run"),
    (M::CopyPickStrandsLater, "gx-core::control::cast::run"),
    (
        M::PlacesNeedEveryTarget,
        "gx-core::control::cast::candidates::feasible::joint",
    ),
    (M::PlaceStrandsLater, "gx-core::control::cast::resolving"),
    (M::FilterPlaceKeepsRepeat, "gx-core::control::cast::resolving"),
    (
        M::AnotherTargetReadsAsWord,
        "gx-core::control::cast::candidates::feasible::joint",
    ),
    (M::GoneTargetBlocksTheRest, "gx-core::control::cast::modes"),
];
