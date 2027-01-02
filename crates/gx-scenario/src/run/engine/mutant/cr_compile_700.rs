//! `gx-scenario::run::engine::mutant::cr_compile_700`: wrong compiles of the
//! defined words of CR 700 that are filters, and of the counter kinds with no
//! rules meaning of their own (CR 122.1), the wrong engines that break the
//! producer itself (docs/hld/16-scenarios.md, "Oracle faces"). A variant is a
//! one-line wrong branch in `gx-compile` behind `toggle::on("name")`, turned
//! on while the scenario's `oracle` card table is built ([`toggle`] names it).
//! To add one: add the variant to `group!`, a `toggle` arm, a `SCOPED` row (CR
//! ids, the scenario stems that must fail on it) and a `HOMES` row, and the
//! toggle call site.

group! {
    CrCompile700;
    /// "Historic" forgets the Sagas of its list of artifacts, legendaries and
    /// Sagas (wrong, CR 700.6).
    HistoricForgetsSagas,
    /// "Historic" forgets the legendaries of its list (wrong, CR 700.6).
    HistoricForgetsLegendaries,
    /// "Outlaw" forgets the Pirates of its list of Assassins, Mercenaries,
    /// Pirates, Rogues and Warlocks (wrong, CR 700.12).
    OutlawForgetsPirates,
    /// Every counter with no rules meaning of its own compiles to the first
    /// such kind's id, so "remove three spore counters" counts oil counters
    /// (wrong, CR 122.1).
    PlainCountersShareOneId,
    /// A hone counter compiles to a kind that means nothing (wrong, CR 122.1j).
    HoneCounterIsPlain,
    /// Rad counters are put on a player as energy counters (wrong, CR 122.1i).
    RadCounterIsEnergy,
    /// The counters with no rules meaning past the 80th take the ids of the power/toughness
    /// and the keyword counters (wrong, CR 122.1).
    PlainCounterIdsRunOn,
    /// Proliferate adds only the `+1/+1` and `-1/-1` kinds a permanent holds,
    /// so a spore counter stays as it was (wrong, CR 701.34a).
    ProliferateListedKindsOnly,
    /// "Pay {cost}. If you don't, ..." keeps its payment mandatory: the mana
    /// window opens with no question and no way out (wrong, CR 118.12, 118.3c).
    PayIfYouDontForced,
    /// A mandatory payment that is not mana (a card returned from a graveyard)
    /// may be declined like one of mana: the seat is asked, and declining takes
    /// the "if you can't" result (wrong, CR 118.12; only mana alone may be left
    /// unpaid, 118.3c).
    MustPaymentDeclined,
    /// A keyword counter compiles to an id below the keyword counters', so
    /// "put a flying counter on it" gives no flying (wrong, CR 122.1b).
    KeywordCountersPlain,
    /// "A creature you controlled left the battlefield this turn" reads any
    /// permanent's departure (wrong, CR 400.7).
    CreatureLeftAnyPermanent,
    /// "A creature died under your control this turn" reads every seat's
    /// creature deaths (wrong, CR 700.4).
    CreatureDiedAnyControl,
    /// A later mode's "that creature" is the one that an earlier mode chose (wrong, CR 700.2, 608.2c).
    ModeNamesTheObjectBefore,
    /// "An opponent chooses one" lowers with the controller as the chooser,
    /// so the caster is asked for the mode (wrong, CR 700.2e).
    ModesByOtherForgotten,
    /// "Whenever you face a dilemma" asks for no dilemma to be counted, so the
    /// tally is never kept and the trigger is never heard (wrong, CR 700.17).
    DilemmaCapForgotten,
    /// A target that "was activated this turn" asks for no permanent to be
    /// marked as an ability goes on the stack, so none ever is (wrong, CR 700.10).
    ActivatedMarkForgotten,
    /// Whether a mode was chosen is read from the target of the mode beside it (CR 700.2c).
    ModeToldByAnotherTarget,
    /// A discarded card cast from the graveyard skips the graveyard check, so a
    /// card replaced to exile is still offered (wrong, CR 701.9c).
    DiscardCastIgnoresGraveyard,
    /// One instruction before the modes does not act on the chosen modes' targets,
    /// so the spell's shared effect is left out (wrong, CR 700.2, 608.2c).
    SharedTextDropped,
    /// The shared instruction before the modes acts on the first target place only,
    /// not on every target chosen (wrong, CR 700.2c).
    SharedTextFirstTargetOnly,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HistoricForgetsSagas,
        &["700.6"],
        &["historic-means-artifact-legendary-or-saga"],
    ),
    (
        M::HistoricForgetsLegendaries,
        &["700.6"],
        &["historic-means-artifact-legendary-or-saga"],
    ),
    (
        M::OutlawForgetsPirates,
        &["700.12"],
        &["an-outlaw-is-an-assassin-mercenary-pirate-rogue-or-warlock"],
    ),
    (
        M::PlainCountersShareOneId,
        &["122.6"],
        &["a-real-plain-counter-is-removed-as-a-cost"],
    ),
    (
        M::HoneCounterIsPlain,
        &["122.1j"],
        &["a-real-creature-puts-hone-counters-on-each-equipment"],
    ),
    (
        M::RadCounterIsEnergy,
        &["122.1i"],
        &["a-real-spell-gives-each-player-rad-counters"],
    ),
    (
        M::PlainCounterIdsRunOn,
        &["122.6"],
        &["a-real-counter-of-its-own-name-changes-no-power-until-two-are-removed"],
    ),
    (
        M::ProliferateListedKindsOnly,
        &["122.1"],
        &["proliferate-adds-every-kind-the-permanent-holds"],
    ),
    (
        M::PayIfYouDontForced,
        &["118.12a"],
        &["pay-or-lose-the-game-may-be-declined"],
    ),
    (
        M::MustPaymentDeclined,
        &["118.12"],
        &["a-real-required-return-is-made-with-no-question"],
    ),
    (
        M::KeywordCountersPlain,
        &["601.2c", "122.1b"],
        &[
            "a-real-spell-puts-a-flying-counter-on-its-target",
            "a-real-token-gets-the-keyword-counter-its-controller-picks",
        ],
    ),
    (M::CreatureLeftAnyPermanent, &["701.8a"], &["a-real-lesson-counts-only-a-creature-you-controlled-leaving"]),
    (
        M::CreatureDiedAnyControl,
        &["603.4"],
        &["an-end-step-trigger-reads-only-a-creature-that-died-under-your-control"],
    ),
    (
        M::ModeNamesTheObjectBefore,
        &["700.2"],
        &["a-real-spell-takes-a-creature-and-then-copies-one-for-each-other"],
    ),
    (
        M::ModesByOtherForgotten,
        &["700.2e"],
        &["a-real-opponent-chooses-the-mode-of-a-sorcery-that-the-caster-picks-the-player-for"],
    ),
    (
        M::DilemmaCapForgotten,
        &["700.17"],
        &["a-real-creature-grows-for-the-player-who-chooses-the-modes"],
    ),
    (
        M::ActivatedMarkForgotten,
        &["700.10"],
        &["a-real-instant-reaches-only-a-planeswalker-that-was-activated"],
    ),
    (
        M::ModeToldByAnotherTarget,
        &["700.2c"],
        &["a-real-spell-of-eight-targets-does-only-the-modes-chosen"],
    ),
    (
        M::DiscardCastIgnoresGraveyard,
        &["701.9c"],
        &["a-real-wizard-cannot-cast-a-discarded-card-replaced-to-exile"],
    ),
    (
        M::SharedTextDropped,
        &["700.2"],
        &["a-shared-instruction-before-modes-returns-each-chosen-mode-target"],
    ),
    (
        M::SharedTextFirstTargetOnly,
        &["700.2c"],
        &["a-shared-instruction-before-modes-returns-each-chosen-mode-target"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HistoricForgetsSagas, "gx-compile::filter::word"),
    (M::HistoricForgetsLegendaries, "gx-compile::filter::word"),
    (M::OutlawForgetsPirates, "gx-compile::filter::word"),
    (M::PlainCountersShareOneId, "gx-compile::routine::counter"),
    (M::HoneCounterIsPlain, "gx-compile::routine::counter"),
    (M::RadCounterIsEnergy, "gx-compile::routine::counter"),
    (M::PlainCounterIdsRunOn, "gx-compile::routine::counter"),
    (M::ProliferateListedKindsOnly, "gx-compile::routine::proliferate"),
    (M::PayIfYouDontForced, "gx-compile::routine::pay"),
    (M::MustPaymentDeclined, "gx-compile::routine::pay"),
    (M::KeywordCountersPlain, "gx-compile::routine::counter"),
    (M::CreatureLeftAnyPermanent, "gx-front::lower::history"),
    (M::CreatureDiedAnyControl, "gx-front::lower::history"),
    (M::ModeNamesTheObjectBefore, "gx-compile::routine::modal"),
    (M::ModesByOtherForgotten, "gx-front::lower::modal"),
    (M::DilemmaCapForgotten, "gx-compile::layout::trigger"),
    (M::ActivatedMarkForgotten, "gx-compile::layout"),
    (M::ModeToldByAnotherTarget, "gx-compile::routine::modal"),
    (M::DiscardCastIgnoresGraveyard, "gx-compile::effects::play"),
    (M::SharedTextDropped, "gx-front::lower::modal"),
    (M::SharedTextFirstTargetOnly, "gx-front::lower::modal"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::HistoricForgetsSagas => "historic-forgets-sagas",
        M::HistoricForgetsLegendaries => "historic-forgets-legendaries",
        M::OutlawForgetsPirates => "outlaw-forgets-pirates",
        M::PlainCountersShareOneId => "plain-counters-share-one-id",
        M::HoneCounterIsPlain => "hone-counter-is-plain",
        M::RadCounterIsEnergy => "rad-counter-is-energy",
        M::PlainCounterIdsRunOn => "plain-counter-ids-run-on",
        M::ProliferateListedKindsOnly => "proliferate-listed-kinds-only",
        M::PayIfYouDontForced => "pay-if-you-dont-forced",
        M::MustPaymentDeclined => "must-payment-declined",
        M::KeywordCountersPlain => "keyword-counters-plain",
        M::CreatureLeftAnyPermanent => "creature-left-any-permanent",
        M::CreatureDiedAnyControl => "creature-died-under-any-control",
        M::ModeNamesTheObjectBefore => "mode-names-the-objects-of-the-one-before",
        M::ModesByOtherForgotten => "modes-by-other-forgotten",
        M::DilemmaCapForgotten => "dilemma-cap-forgotten",
        M::ActivatedMarkForgotten => "activated-mark-forgotten",
        M::ModeToldByAnotherTarget => "mode-told-by-another-target",
        M::DiscardCastIgnoresGraveyard => "discard-cast-ignores-graveyard",
        M::SharedTextDropped => "shared-text-dropped",
        M::SharedTextFirstTargetOnly => "shared-text-first-target-only",
    }
}
