// group: PayByDoing + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::pay_by_doing`: the wrong lowerings of
//! "you may [do something]; if you do, ..." where the thing done is an action
//! (CR 608.2c, 608.2d): a wrong branch in `gx-front` behind `toggle::on`.

#![allow(clippy::enum_variant_names)]

group! {
    PayByDoing;
    /// A spree mode's read of its own mill keeps no card filter: the pick
    /// offers every milled card (wrong, CR 702.172a, 608.2c, 701.17a).
    PayByDoingSpreeReadsAll,
    /// The action is forced: no yes or no is asked and the draw always happens
    /// (wrong, CR 608.2d).
    PayByDoingNotAsked,
    /// The step after the action sits outside the choice, so a no still does
    /// it (wrong, CR 608.2c).
    PayByDoingRestUnconditional,
    /// The arm of "if you don't" is dropped: a no does nothing (wrong, CR 608.2c).
    PayByDoingElseDropped,
    /// An optional pick of one card with an "if you don't" arm: the arm never
    /// runs, a done or an empty pick does nothing (wrong, CR 608.2c, 608.2d).
    PayByDoingPickElseNever,
    /// The same pick: the arm runs after a card was picked too (wrong, CR 608.2c).
    PayByDoingPickElseAlways,
    /// A payment by another player asks the ability's controller instead of the
    /// payer (wrong, CR 118.12, 608.2d).
    PayByDoingAsksController,
    /// An optional attach is never done: the step after it still follows a yes
    /// (wrong, CR 701.3a, 608.2c).
    PayByDoingAttachDropped,
    /// An optional forage is forced: no yes or no is asked and three cards
    /// always leave the graveyard (wrong, CR 701.61a, 608.2d).
    PayByDoingForageForced,
    /// The step after an optional forage follows a no, or a forage that could
    /// not be done, too (wrong, CR 608.2c).
    PayByDoingForageRestUnconditional,
    /// A control transfer omits its layer-2 control effect, leaving the
    /// permanent with its controller while running the rest (wrong, CR 613.1b).
    PayByDoingGainControlNoControl,
    /// A control transfer skips its battlefield check, running the rest even
    /// after the permanent left (wrong, CR 608.2c, 400.7).
    PayByDoingGainControlRunsIfGone,
    /// A control transfer skips its live-seat / unchanged-controller check,
    /// running the rest even if the recipient left the game (wrong, CR 800.4b, 608.2c).
    PayByDoingGainControlRunsWhenUnchanged,
    /// A player given a permanent they control until end of turn gets no second
    /// effect, so it goes back when the turn ends (wrong, CR 611.2a, 613.7a).
    GainedAgainByItsControllerIsNothing,
    /// An act that can't be done is offered, or counts as done (wrong, CR 118.3, 118.12, 608.2d).
    ActAlwaysPossible,
    /// Of two exiled cards an act puts into graveyards, or two cards it puts on a library's bottom, only one is
    /// put (wrong, CR 118.3, 608.2c).
    PayByDoingExiledPutsOne,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong lowerings: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PayByDoingSpreeReadsAll,
        &["701.17a"],
        &["a-real-spree-mode-mills-four-then-puts-two-milled-into-hand"],
    ),
    (
        M::PayByDoingNotAsked,
        &["118.12"],
        &[
            "a-real-may-draw-then-discard-declined-does-nothing",
            "a-real-may-have-a-target-player-lose-life-declined-does-nothing",
            "a-real-target-opponent-may-take-damage-no-draws-three",
            "a-real-target-opponent-may-have-you-draw-no-loses-life",
            "a-real-may-put-it-on-the-library-declined-returns-it-to-the-hand",
            "a-real-counter-unless-its-controller-discards-their-hand-declined-counters-it",
            "a-real-target-opponent-may-have-you-create-tokens-no-puts-counters-on-it",
            "a-real-may-attach-it-declined-leaves-it-loose-and-gives-nothing",
            "a-real-may-attach-it-of-another-seat-asks-only-its-controller",
            "a-real-may-put-a-stun-counter-declined-puts-none",
            "a-real-may-choose-a-colour-declined-gives-nothing",
            "a-real-may-choose-a-colour-of-another-seat-asks-only-its-controller",
            "a-real-golem-sleeps-on-when-its-price-was-refused",
            "a-real-opponent-who-draws-nothing-lets-the-spirit-grow",
            "a-real-processor-that-declines-makes-nobody-discard",
        ],
    ),
    (
        M::PayByDoingRestUnconditional,
        &["118.12"],
        &[
            "a-real-may-draw-then-discard-declined-does-nothing",
            "a-real-may-put-a-hand-card-on-the-bottom-declined-draws-nothing",
            "a-real-may-have-a-target-player-lose-life-declined-does-nothing",
            "a-real-may-attach-it-declined-leaves-it-loose-and-gives-nothing",
            "a-real-may-put-a-stun-counter-declined-puts-none",
        ],
    ),
    (
        M::PayByDoingElseDropped,
        &["118.12"],
        &[
            "a-real-may-put-it-on-the-library-declined-returns-it-to-the-hand",
            "a-real-target-opponent-may-have-you-draw-no-loses-life",
            "a-real-may-pick-a-milled-land-declined-gets-a-counter",
            "a-real-target-opponent-may-have-you-create-tokens-no-puts-counters-on-it",
            "a-real-opponent-who-draws-nothing-lets-the-spirit-grow",
            "a-real-permanent-tapped-in-response-cannot-be-tapped-for-the-price",
        ],
    ),
    (
        M::PayByDoingPickElseNever,
        &["118.12", "608.2d", "118.12a"],
        &[
            "a-real-may-pick-a-milled-land-declined-gets-a-counter",
            "a-real-may-pick-with-no-land-milled-asks-nothing-and-gets-a-counter",
            "a-real-creature-is-sacrificed-when-no-card-is-put-on-the-bottom",
            "a-real-creature-is-sacrificed-with-no-card-to-put-on-the-bottom",
        ],
    ),
    (
        M::PayByDoingPickElseAlways,
        &["118.12", "118.12a"],
        &["a-real-may-pick-a-milled-land-puts-it-in-hand-and-no-counter",
            "a-real-creature-stays-for-a-card-put-on-the-bottom-of-the-library",
        ],
    ),
    (
        M::PayByDoingAsksController,
        &["118.12", "608.2d"],
        &[
            "a-real-counter-unless-its-controller-discards-their-hand-declined-counters-it",
            "a-real-counter-unless-its-controller-discards-their-hand-yes-discards-and-keeps-it",
            "a-real-target-opponent-may-have-you-create-tokens-no-puts-counters-on-it",
            "a-real-target-opponent-may-have-you-create-tokens-yes-makes-two-and-no-counters",
            "a-real-opponent-draws-four-or-the-spirit-grows",
            "a-real-wizard-taxes-the-player-who-drew-one-more",
        ],
    ),
    (
        M::PayByDoingAttachDropped,
        &["118.12"],
        &[
            "a-real-may-attach-it-yes-attaches-and-gives-first-strike",
            "a-real-may-attach-it-of-another-seat-asks-only-its-controller",
        ],
    ),
    (
        M::PayByDoingForageForced,
        &["701.61a", "118.12"],
        &[
            "a-real-may-forage-no-keeps-the-graveyard-and-draws-nothing",
            "a-real-may-forage-of-another-seat-asks-only-its-controller",
        ],
    ),
    (
        M::PayByDoingForageRestUnconditional,
        &["118.12"],
        &[
            "a-real-may-forage-no-keeps-the-graveyard-and-draws-nothing",
            "a-real-may-forage-with-a-short-graveyard-is-not-asked-and-draws-nothing",
        ],
    ),
    (
        M::PayByDoingGainControlNoControl,
        &["118.12", "613.1b"],
        &[
            "a-real-control-gift-ability-gives-permanent-and-draws",
            "a-real-control-gift-modal-spell-gives-permanent-and-draws-three",
            "a-real-combat-damage-control-gift-gives-itself-and-draws",
        ],
    ),
    (
        M::PayByDoingGainControlRunsIfGone,
        &["118.12"],
        &["a-real-combat-damage-control-gift-skips-when-gone"],
    ),
    (
        M::PayByDoingGainControlRunsWhenUnchanged,
        &["118.12", "800.4b"],
        &["a-real-combat-damage-control-gift-skips-when-seat-leaves"],
    ),
    (
        M::GainedAgainByItsControllerIsNothing,
        &["613.1b"],
        &["a-player-given-what-they-hold-until-end-of-turn-keeps-it"],
    ),
    (
        M::ActAlwaysPossible,
        &["118.12", "121.2b"],
        &[
            "a-real-offer-to-draw-passes-players-who-cannot",
            "a-real-return-costs-as-many-counters-as-the-mana-value",
            "a-real-elemental-heals-nobody-when-no-counter-comes-off",
            "a-real-automaton-with-one-counter-around-asks-nothing",
            "a-real-processor-with-no-exiled-card-of-an-opponent-asks-nothing",
            "a-real-processor-that-needs-two-exiled-cards-asks-nothing-for-one",
        ],
    ),
    (
        M::PayByDoingExiledPutsOne,
        &["118.12"],
        &[
            "a-real-processor-puts-two-exiled-cards-into-two-graveyards",
            "a-real-processor-that-needs-two-exiled-cards-asks-nothing-for-one",
            "a-real-processor-counters-a-spell-for-two-exiled-cards",
            "a-real-beast-stays-for-two-cards-put-on-the-bottom-of-the-library",
            "a-real-beast-is-sacrificed-with-one-card-to-put-on-the-bottom",
        ],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PayByDoingSpreeReadsAll, "gx-front::lower::spree"),
    (
        M::PayByDoingNotAsked,
        "gx-front::lower::lanes::pay_by_doing",
    ),
    (
        M::PayByDoingRestUnconditional,
        "gx-front::lower::lanes::pay_by_doing",
    ),
    (
        M::PayByDoingElseDropped,
        "gx-front::lower::lanes::pay_by_doing",
    ),
    (
        M::PayByDoingPickElseNever,
        "gx-compile::routine::flow::may::pick",
    ),
    (
        M::PayByDoingPickElseAlways,
        "gx-compile::routine::flow::may::pick",
    ),
    (
        M::PayByDoingAsksController,
        "gx-front::lower::lanes::pay_by_doing",
    ),
    (
        M::PayByDoingAttachDropped,
        "gx-front::lower::lanes::pay_by_doing",
    ),
    (M::PayByDoingForageForced, "gx-front::lower::pay"),
    (M::PayByDoingForageRestUnconditional, "gx-front::lower::pay"),
    (
        M::PayByDoingGainControlNoControl,
        "gx-compile::routine::seam::gain_control",
    ),
    (
        M::PayByDoingGainControlRunsIfGone,
        "gx-compile::routine::seam::gain_control",
    ),
    (
        M::PayByDoingGainControlRunsWhenUnchanged,
        "gx-compile::routine::seam::gain_control",
    ),
    (
        M::GainedAgainByItsControllerIsNothing,
        "gx-compile::routine::seam::gain_control",
    ),
    (M::ActAlwaysPossible, "gx-compile::routine::flow::may"),
    (M::PayByDoingExiledPutsOne, "gx-front::lower::pay"),
];

pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PayByDoingSpreeReadsAll => "pay-by-doing-spree-reads-all",
        M::PayByDoingNotAsked => "pay-by-doing-not-asked",
        M::PayByDoingRestUnconditional => "pay-by-doing-rest-unconditional",
        M::PayByDoingElseDropped => "pay-by-doing-else-dropped",
        M::PayByDoingPickElseNever => "pay-by-doing-pick-else-never",
        M::PayByDoingPickElseAlways => "pay-by-doing-pick-else-always",
        M::PayByDoingAsksController => "pay-by-doing-asks-controller",
        M::PayByDoingAttachDropped => "pay-by-doing-attach-dropped",
        M::PayByDoingForageForced => "pay-by-doing-forage-forced",
        M::PayByDoingForageRestUnconditional => "pay-by-doing-forage-rest-unconditional",
        M::PayByDoingGainControlNoControl => "pay-by-doing-gain-control-no-control",
        M::PayByDoingGainControlRunsIfGone => "pay-by-doing-gain-control-runs-if-gone",
        M::PayByDoingGainControlRunsWhenUnchanged => {
            "pay-by-doing-gain-control-runs-when-unchanged"
        }
        M::GainedAgainByItsControllerIsNothing => "gained-again-by-its-controller-is-nothing",
        M::ActAlwaysPossible => "act-always-possible",
        M::PayByDoingExiledPutsOne => "pay-by-doing-exiled-puts-one",
    }
}
