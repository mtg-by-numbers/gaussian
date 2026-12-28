//! `gx-scenario::run::engine::mutant::m1p_choose`: the wrong compiles of the
//! M1P-19 lane (choices on resolution, CR 608.2d). A variant is a one-line
//! wrong branch in `gx-compile::routine::m1p_choose` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`], read by `cr_compile`'s `compile_toggle`).

use super::hooks::Hooks;

group! {
    M1pChoose;
    /// "Discard any number of cards" puts the chosen cards into exile, not
    /// their owner's graveyard (wrong, CR 701.9a).
    DiscardAnyToExile,
    /// "Sacrifice any number of other permanents" lists one pick, not as many
    /// as the controller chooses (wrong, CR 608.2d).
    SacrificeAnyPicksOne,
    /// A discard whose cards a later instruction reads moves them with no
    /// discard cause, so no discard replacement or trigger sees it (wrong,
    /// CR 701.9a).
    DiscardThisWayNoCause,
    /// A read of the cards a discard left also tests the graveyard, so a card a
    /// replacement sent to exile is not counted (wrong, CR 701.9c, 400.7j).
    DiscardThisWayReadsGraveyard,
    /// A count of the cards discarded, milled or exiled this way is made as its
    /// own instruction runs, so a card an instruction between moved on is not
    /// counted (wrong, CR 608.2i).
    ThisWayReadAfterLaterMoves,
    /// A test of a permanent exiled or sacrificed this way reads the card where it went, not
    /// the permanent as it was (wrong, CR 109.2, 608.2h, 608.2i).
    MovedPermanentTestedAsCard,
    /// A pump amount computed from a negative number stays negative: "gets
    /// +X/+X where X is its power" subtracts when the power is below 0
    /// (wrong, CR 107.1b).
    PumpAmountKeepsNegative,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DiscardAnyToExile,
        &["701.9a"],
        &["a-real-saga-discards-any-number-then-draws-that-many"],
    ),
    (
        M::SacrificeAnyPicksOne,
        &["701.21a"],
        &["a-real-sacrifice-of-any-number-is-one-pick-list"],
    ),
    (
        M::DiscardThisWayNoCause,
        &["701.9a"],
        &["a-spell-reads-the-cards-it-discarded-this-way"],
    ),
    (
        M::DiscardThisWayReadsGraveyard,
        &["701.9c"],
        &["a-discard-replaced-to-exile-is-found-by-this-way"],
    ),
    (
        M::ThisWayReadAfterLaterMoves,
        &["608.2i"],
        &[
            "a-card-discarded-this-way-counts-after-dredge-returns-it",
            "two-cards-discarded-this-way-count-after-both-dredge-back",
            "a-land-discarded-this-way-is-no-nonland-card-after-dredge",
            "a-land-discarded-this-way-draws-again-after-dredge-returns-it",
            "a-pirate-exiled-this-way-is-read-after-its-return",
            "an-island-that-was-a-mountain-as-it-was-sacrificed-costs-no-life",
            "an-island-that-was-a-forest-as-it-was-sacrificed-pays-an-upkeep",
        ],
    ),
    (
        M::MovedPermanentTestedAsCard,
        &["608.2i"],
        &[
            "a-copy-of-a-pirate-exiled-this-way-draws",
            "a-creature-made-a-pirate-exiled-this-way-draws",
            "a-face-down-pirate-exiled-this-way-draws-nothing",
            "an-island-that-was-a-mountain-as-it-was-sacrificed-costs-no-life",
            "an-island-that-was-a-forest-as-it-was-sacrificed-pays-an-upkeep",
        ],
    ),
    (
        M::PumpAmountKeepsNegative,
        &["107.1b"],
        &["a-negative-x-in-a-pump-is-zero"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DiscardAnyToExile, "gx-compile::routine::m1p_choose"),
    (M::SacrificeAnyPicksOne, "gx-compile::routine::sacrifice_any"),
    (M::DiscardThisWayNoCause, "gx-compile::routine::discard_this_way"),
    (M::DiscardThisWayReadsGraveyard, "gx-compile::routine::sacrifice"),
    (M::ThisWayReadAfterLaterMoves, "gx-compile::routine::look_back"),
    (M::MovedPermanentTestedAsCard, "gx-compile::routine::look_back"),
    (M::PumpAmountKeepsNegative, "gx-compile::effects::dynamic"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DiscardAnyToExile => "discard-any-to-exile",
        M::SacrificeAnyPicksOne => "sacrifice-any-one",
        M::DiscardThisWayNoCause => "discard-this-way-no-cause",
        M::DiscardThisWayReadsGraveyard => "discard-this-way-reads-graveyard",
        M::ThisWayReadAfterLaterMoves => "this-way-read-after-later-moves",
        M::MovedPermanentTestedAsCard => "moved-permanent-tested-as-card",
        M::PumpAmountKeepsNegative => "pump-amount-keeps-negative",
    }
}

/// The snapshot and hook plan of one of this group's wrong compiles: a
/// program-only group runs no engine hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
