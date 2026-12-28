// group: OwnEntryChoice + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::own_entry_choice`: the engine points for a permanent's own choice as it enters, ordered with
//! the other effects on its entering (`gx-core::act::entering::own`, `gx-core::replace`; CR 616.1e, 614.1c, 614.12a). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each
//! engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    OwnEntryChoice;
    /// A permanent's own choice as it enters is outside the order of its entering effects (wrong, CR 616.1e).
    OwnEntryChoiceAlwaysLast,
    /// The answer to that choice forgets which effects the entering has met, so one applies again (wrong, CR 614.5).
    OwnEntryChoiceForgetsApplied,
    /// What a created token does itself as it enters is applied before the other effects, unasked (wrong, CR 616.1e).
    TokenEntryGoesFirst,
    /// What a copied card does itself as the copy enters is applied before the other effects, unasked (wrong, CR 616.1e).
    CopiedEntryGoesFirst,
    /// The card that a land of another player asks for is put among the active player's rows, away from its question
    /// (wrong, CR 614.1c).
    ShownCardRankedAlone,
    /// A riot, a devour or another early choice is asked before that of a player who comes first (wrong, CR 101.4).
    EarlyChoiceOutOfTurn,
    /// A devour or another early choice of a later player is asked before an earlier one orders the effects on
    /// their own permanents (wrong, CR 101.4).
    EarlyChoiceBeforeAnyOrder,
    /// An early choice waits for the other effects on its own permanent when a token of another player stands before it
    /// (wrong, CR 101.4).
    EarlyTurnAtTheMark,
    /// A player's other choices as their permanents enter are asked after a later player's orders (wrong, CR 101.4).
    PlainChoiceAfterLaterOrders,
    /// A token made in place of a death stands behind everything that enters, whoever it enters for (wrong, CR
    /// 101.4, 101.4d).
    TokenAfterEveryEntry,
    /// A token made in place of a death asks its player before the open choice of an earlier one (wrong, CR 101.4).
    TokenBeforeAnEarlierChoice,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OwnEntryChoiceAlwaysLast, "own-entry-choice-always-last"),
    (M::OwnEntryChoiceForgetsApplied, "own-entry-choice-forgets-applied"),
    (M::TokenEntryGoesFirst, "token-entry-goes-first"),
    (M::CopiedEntryGoesFirst, "copied-entry-goes-first"),
    (M::ShownCardRankedAlone, "shown-card-ranked-alone"),
    (M::EarlyChoiceOutOfTurn, "early-choice-out-of-turn"),
    (M::EarlyChoiceBeforeAnyOrder, "early-choice-before-any-order"),
    (M::EarlyTurnAtTheMark, "early-turn-at-the-mark"),
    (M::PlainChoiceAfterLaterOrders, "plain-choice-after-later-orders"),
    (M::TokenAfterEveryEntry, "token-after-every-entry"),
    (M::TokenBeforeAnEarlierChoice, "token-before-an-earlier-choice"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OwnEntryChoiceAlwaysLast,
        &["614.12a", "616.1f"],
        &[
            "a-chosen-riot-is-ordered-with-an-opponents-enters-tapped",
            "a-chosen-word-is-ordered-with-an-effect-that-taps",
            "a-land-declined-to-reveal-for-after-the-other-effect-stays-tapped",
            "a-land-that-leaves-at-its-reveal-in-the-order-takes-the-question-along",
            "unleash-is-answered-in-the-order-of-the-entering-effects",
        ],
    ),
    (
        M::OwnEntryChoiceForgetsApplied,
        &["616.1f"],
        &["a-land-declined-to-reveal-for-after-the-other-effect-stays-tapped"],
    ),
    (
        M::TokenEntryGoesFirst,
        &["616.1e", "616.1f"],
        &[
            "a-token-that-enters-tapped-is-untapped-by-an-effect-applied-after",
            "each-doubled-token-orders-its-own-enters-tapped",
        ],
    ),
    (
        M::CopiedEntryGoesFirst,
        &["616.1f"],
        &[
            "a-copied-land-declined-to-reveal-for-after-the-other-effect-stays-tapped",
            "a-copied-land-declined-to-reveal-for-before-the-other-effect-enters-untapped",
        ],
    ),
    (
        M::ShownCardRankedAlone,
        &["614.1c"],
        &[
            "a-land-of-another-player-shows-no-card-when-they-decline",
            "two-lands-of-two-other-players-show-one-card-and-none",
            "two-lands-of-two-other-players-show-no-card-and-then-one",
        ],
    ),
    (
        M::EarlyChoiceOutOfTurn,
        &["101.4"],
        &[
            "a-land-asks-before-the-riot-of-a-later-player",
            "a-land-of-the-active-player-asks-before-the-devour-of-another",
            "three-players-answer-as-their-permanents-enter-in-turn-order",
        ],
    ),
    (
        M::EarlyChoiceBeforeAnyOrder,
        &["101.4"],
        &[
            "a-player-orders-effects-before-the-devour-of-a-later-player",
            "three-players-devour-and-order-in-turn-order",
        ],
    ),
    (
        M::EarlyTurnAtTheMark,
        &["101.4"],
        &[
            "a-devour-after-two-players-orders-comes-before-the-token-it-stands-behind",
            "a-devour-behind-a-token-is-asked-before-the-orders-of-its-player",
            "a-later-players-copy-behind-a-token-of-the-last-player-is-chosen-before-its-other-effects",
        ],
    ),
    (
        M::PlainChoiceAfterLaterOrders,
        &["101.4"],
        &[
            "a-plain-choice-an-order-and-a-copy-are-asked-in-turn-order",
            "a-plain-choice-of-the-first-player-is-asked-before-the-order-of-a-later-one",
        ],
    ),
    (
        M::TokenAfterEveryEntry,
        &["101.4"],
        &[
            "a-token-for-the-first-player-is-ordered-before-the-later-player-goes-on",
            "a-players-choices-for-a-token-come-before-the-order-of-the-next-player",
        ],
    ),
    (
        M::TokenBeforeAnEarlierChoice,
        &["101.4"],
        &["a-choice-of-the-first-player-comes-before-the-order-for-a-later-players-token"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OwnEntryChoiceAlwaysLast, "gx-core::act::entering"),
    (M::OwnEntryChoiceForgetsApplied, "gx-core::control::replace"),
    (M::TokenEntryGoesFirst, "gx-core::act::entering"),
    (M::CopiedEntryGoesFirst, "gx-core::act::entering"),
    (M::ShownCardRankedAlone, "gx-core::replace::apnap"),
    (M::EarlyChoiceOutOfTurn, "gx-core::control::replace"),
    (M::EarlyChoiceBeforeAnyOrder, "gx-core::replace::apnap"),
    (M::EarlyTurnAtTheMark, "gx-core::replace::apnap"),
    (M::PlainChoiceAfterLaterOrders, "gx-core::replace::apnap"),
    (M::TokenAfterEveryEntry, "gx-core::replace::rider"),
    (M::TokenBeforeAnEarlierChoice, "gx-core::replace::apnap"),
];
