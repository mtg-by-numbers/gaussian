// group: DepartedRoutine + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::departed_routine`: the engine points for
//! a spell that leaves the stack while it resolves (CR 608.2, 400.7: "exile this
//! spell", then more text that asks a choice) or whose caster leaves the game then
//! (CR 608.2m, 800.4a). A variant is a one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points").

group! {
    DepartedRoutine;
    /// A resolving spell that left the stack has no text left to run once a
    /// choice it posed is answered: the rest of its text is dropped (wrong,
    /// CR 608.2).
    DepartedSpellTextLost,
    /// The spell of a player who leaves while it resolves goes at once, and the rest of its text reads
    /// 0 for what was chosen as it was cast: X, kicks, targets of later parts (wrong, CR 608.2m).
    DepartedSpellValuesLost,
    /// The text of a departed player's spell still moves the spell itself (wrong, CR 800.4a).
    DepartedSpellMovesItself,
    /// A departed player's spell goes where it would with its caster in the game once its text has
    /// ended: to its owner's graveyard (wrong, CR 800.4a).
    SpellOfALeaverToItsZone,
    /// A cast whose target or mode an opponent was asked to choose goes back when they leave
    /// (wrong, CR 800.4g: its controller names another opponent).
    CastGoesBackWithItsChooser,
    /// A cast taken back after the opponent asked in it left puts them back into the game (wrong,
    /// CR 104.3a).
    CastBackBringsItsChooserBack,
    /// More owned objects than one batch holds do not leave (wrong, CR 800.4a).
    WideDepartureInOneBatch,
    /// What triggered on a departure in the middle of a cast goes with the cast when it goes back
    /// (wrong, CR 104.3a, 603.2: the departure stands).
    CastBackForgetsWhoLost,
    /// What a player who left in the middle of a cast had taken stays theirs until the cast is over
    /// (wrong, CR 800.4a: those effects end at once).
    DepartedControlLastsThroughTheCast,
    /// A card exiled until a leaver's permanent left comes back only once the cast is over
    /// (wrong, CR 610.3: immediately after).
    DepartedExileLastsThroughTheCast,
    /// A target that left with its player takes the whole cast back (wrong, CR 608.2b).
    DepartedTargetTakesTheCastBack,
    /// A player who leaves with priority counts as one who passed (wrong, CR 800.4a, 117.4).
    LeaverWithPriorityHasPassed,
    /// The passes made before a triggered ability went on the stack count for it (wrong, CR 117.4).
    PassesOutlastANewTrigger,
    /// A payment that a player makes in a resolution keeps everybody else in the game until it is made
    /// (wrong, CR 104.3a: they leave at once).
    PaymentHoldsABystander,
    /// A permanent picked for a payment that left with its owner still pays (wrong, CR 118.3, 800.4a).
    DepartedPickStillPays,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DepartedSpellTextLost, "departed-spell-text-lost"),
    (M::DepartedSpellValuesLost, "departed-spell-values-lost"),
    (M::DepartedSpellMovesItself, "departed-spell-moves-itself"),
    (M::SpellOfALeaverToItsZone, "departed-spell-to-its-zone"),
    (M::CastGoesBackWithItsChooser, "cast-goes-back-with-its-chooser"),
    (M::CastBackBringsItsChooserBack, "cast-back-brings-its-chooser-back"),
    (M::WideDepartureInOneBatch, "wide-departure-in-one-batch"),
    (M::CastBackForgetsWhoLost, "cast-back-forgets-who-lost"),
    (M::DepartedControlLastsThroughTheCast, "departed-control-lasts-through-the-cast"),
    (M::DepartedExileLastsThroughTheCast, "departed-exile-lasts-through-the-cast"),
    (M::DepartedTargetTakesTheCastBack, "departed-target-takes-the-cast-back"),
    (M::LeaverWithPriorityHasPassed, "leaver-with-priority-has-passed"),
    (M::PassesOutlastANewTrigger, "passes-outlast-a-new-trigger"),
    (M::PaymentHoldsABystander, "payment-holds-a-bystander"),
    (M::DepartedPickStillPays, "departed-pick-still-pays"),
];

/// No point is rule-wide: it is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DepartedSpellTextLost,
        &["701.24a"],
        &["a-sorcery-that-exiles-itself-and-shuffles-every-hand-and-graveyard-resolves"],
    ),
    (
        M::DepartedSpellValuesLost,
        &["608.2m", "800.4"],
        &[
            "the-x-of-a-real-spell-is-read-after-its-caster-left-at-the-first-offer",
            "the-x-of-a-real-spell-counts-the-second-card-found-after-its-caster-left",
            "the-x-of-a-real-spell-is-its-damage-after-its-caster-left-at-the-choice-of-a-colour",
            "the-kicks-of-a-spell-are-read-after-its-caster-left",
            "the-x-of-a-copy-of-a-spell-is-read-after-its-controller-left",
            "the-x-of-a-spell-is-read-after-two-players-left-at-its-questions",
            "a-caster-leaves-as-the-right-half-of-their-fused-spell-asks-and-it-goes-on",
            "a-caster-leaves-in-the-left-half-of-their-fused-spell-and-the-right-half-resolves",
            "a-caster-leaves-at-the-question-of-their-spell-and-its-spliced-damage-is-dealt",
            "a-caster-leaves-at-the-question-of-their-spell-and-its-spliced-damage-kills-its-target",
        ],
    ),
    (
        M::DepartedSpellMovesItself,
        &["800.4"],
        &["another-players-card-that-a-departed-player-cast-is-not-moved-by-its-own-text"],
    ),
    (
        M::SpellOfALeaverToItsZone,
        &["800.4"],
        &[
            "another-players-card-that-a-departed-player-cast-is-exiled",
            "the-card-of-a-departed-players-spell-is-put-into-no-graveyard",
        ],
    ),
    (
        M::CastGoesBackWithItsChooser,
        &["800.4g"],
        &[
            "another-opponent-chooses-the-target-when-the-one-asked-leaves",
            "the-last-opponent-chooses-the-target-after-two-that-were-asked-left",
            "the-new-opponent-may-choose-any-target-but-nothing-of-the-one-who-left",
            "another-opponent-chooses-the-mode-when-the-one-asked-leaves",
        ],
    ),
    (
        M::CastBackBringsItsChooserBack,
        &["800.4g", "800.4"],
        &[
            "a-cast-goes-back-when-no-opponent-left-can-choose-its-target-and-the-leavers-stay-gone",
            "a-cast-goes-back-when-the-departure-in-it-is-too-wide-and-the-player-still-leaves",
        ],
    ),
    (
        M::WideDepartureInOneBatch,
        &["800.4"],
        &["two-departures-wider-than-one-batch-stand-when-their-cast-goes-back"],
    ),
    (
        M::CastBackForgetsWhoLost,
        &["800.4g", "104.3a"],
        &["what-triggers-on-a-loss-in-the-middle-of-an-activation-triggers-though-the-activation-goes-back"],
    ),
    (
        M::DepartedControlLastsThroughTheCast,
        &["800.4g"],
        &[
            "a-creature-that-a-leaver-had-taken-is-its-owners-again-at-the-next-question-of-the-activation",
            "the-opponent-asked-next-may-choose-the-only-creature-which-the-leaver-had-taken",
        ],
    ),
    (
        M::DepartedExileLastsThroughTheCast,
        &["800.4g", "610.3"],
        &[
            "a-card-exiled-until-the-leavers-permanent-leaves-is-back-before-the-next-question",
            "a-conceders-until-exile-is-back-as-part-of-the-concession",
            "a-conceders-two-hand-exiles-give-both-cards-back-to-their-owners",
            "a-conceders-own-card-leaves-with-them-and-the-others-come-back",
            "a-taken-permanent-leaving-with-its-owner-gives-its-exiled-card-back",
            "a-conceders-permanent-owned-by-another-is-exiled-and-gives-its-card-back",
            "a-card-exiled-by-a-conceders-permanent-is-back-for-the-choice-being-made",
        ],
    ),
    (
        M::DepartedTargetTakesTheCastBack,
        &["800.4g"],
        &["a-spell-whose-target-left-with-its-owner-goes-on-to-the-stack"],
    ),
    (
        M::LeaverWithPriorityHasPassed,
        &["117.4"],
        &[
            "the-last-player-to-get-priority-concedes-and-the-step-goes-on",
            "a-spell-does-not-resolve-because-the-last-player-to-get-priority-concedes",
            "the-last-player-to-get-priority-concedes-and-two-are-left",
        ],
    ),
    (
        M::PassesOutlastANewTrigger,
        &["117.4"],
        &[
            "everybody-left-passes-on-what-triggered-as-the-last-player-conceded",
            "the-last-player-to-get-priority-concedes-and-two-are-left",
            "what-triggers-on-a-card-back-from-an-exile-as-a-player-concedes-is-passed-on-by-all",
        ],
    ),
    (
        M::PaymentHoldsABystander,
        &["104.3a"],
        &[
            "who-concedes-while-another-player-pays-in-a-resolution-leaves-at-once",
            "who-conceded-while-another-player-paid-stays-gone-when-it-is-taken-back",
        ],
    ),
    (
        M::DepartedPickStillPays,
        &["118.3"],
        &[
            "a-payment-that-can-no-longer-be-made-when-a-picked-permanent-leaves-with-its-owner-is-not-made",
            "a-payment-is-not-made-when-a-departure-leaves-too-few-permanents-to-pay-it",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DepartedSpellTextLost, "gx-core::control::resolve"),
    (M::DepartedSpellValuesLost, "gx-core::control::resolve::later"),
    (M::DepartedSpellMovesItself, "gx-core::exec"),
    (M::SpellOfALeaverToItsZone, "gx-core::control::leave"),
    (M::CastGoesBackWithItsChooser, "gx-core::control::leave::withdraw"),
    (M::CastBackBringsItsChooserBack, "gx-core::control::leave::withdraw"),
    (M::WideDepartureInOneBatch, "gx-core::control::leave"),
    (M::CastBackForgetsWhoLost, "gx-core::control::leave::withdraw"),
    (M::DepartedControlLastsThroughTheCast, "gx-core::control::leave"),
    (M::DepartedExileLastsThroughTheCast, "gx-core::control::leave"),
    (M::DepartedTargetTakesTheCastBack, "gx-core::control::leave::withdraw"),
    (M::LeaverWithPriorityHasPassed, "gx-core::control::priority"),
    (M::PassesOutlastANewTrigger, "gx-core::control::priority"),
    (M::PaymentHoldsABystander, "gx-core::control::leave::withdraw"),
    (M::DepartedPickStillPays, "gx-core::control::activate"),
];
