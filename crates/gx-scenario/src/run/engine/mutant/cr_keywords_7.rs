// group: CrKeywords7 + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_keywords_7`: a wrong engine of its own
//! for the keyword actions built in #4858's seventh batch (learn, earthbend, recruit, endure, forage), for tiered and for awaken. Each is a
//! wrong lowering behind `toggle::on("name")` ([`toggle`] names it); debug
//! builds only.

group! {
    CrKeywords7;
    /// Learn is not optional: the discard and the draw always happen (wrong,
    /// CR 701.48a).
    LearnForced,
    /// Learn discards the card and draws none (wrong, CR 701.48a).
    LearnNoDraw,
    /// Earthbend gives the land no haste (wrong, CR 701.66a).
    EarthbendNoHaste,
    /// Earthbend never returns the land when it dies or is exiled (wrong,
    /// CR 701.66a).
    EarthbendNoReturn,
    /// The earthbent land returns untapped (wrong, CR 701.66a).
    EarthbendReturnsUntapped,
    /// Recruit makes the token whatever it discarded, a land included (wrong,
    /// CR 701.70a).
    RecruitAnyDiscard,
    /// Recruit never makes the token (wrong, CR 701.70a).
    RecruitNoToken,
    /// Endure always puts the counters: the controller is not asked (wrong,
    /// CR 701.63a).
    EndureCountersOnly,
    /// Recruit's test reads the card it drew, not the card it discarded, when
    /// it is inside another effect (wrong, CR 608.2c, 701.70a).
    RecruitReadsTheDraw,
    /// Endure's counter branch puts no counter (wrong, CR 701.63a).
    EndureNoCounters,
    /// Endure asks the ability's controller, who also gets the token, though another
    /// player controls the permanent (wrong, CR 701.63a).
    EndureAbilityController,
    /// Forage sacrifices any permanent you control, not a Food (wrong,
    /// CR 701.61a).
    ForageSacrificesAny,
    /// Forage exiles two cards, not three (wrong, CR 701.61a).
    ForageExilesTwo,
    /// Detain leaves the activated abilities usable (wrong, CR 701.35a).
    DetainKeepsAbilities,
    /// Detain ends with the turn, not at the detainer's next turn (wrong,
    /// CR 701.35a).
    DetainEndsThisTurn,
    /// Detain of several targets holds only the first (wrong, CR 701.35a).
    DetainFirstTargetOnly,
    /// "Its activated abilities can't be activated" lowers to no rule (wrong,
    /// CR 602.5).
    ActivateBanIgnored,
    /// A spell reads that evidence was collected however it was paid for (wrong, CR 701.59c).
    EvidenceAlwaysCollected,
    /// Collect evidence totals one less than printed (wrong, CR 701.59a).
    EvidenceShortByOne,
    /// A tiered spell may take more than one of its modes (wrong, CR 702.183a).
    TieredTakesSeveral,
    /// Awaken puts its counters after the land is a creature (wrong, CR 702.113a).
    AwakenCountersLate,
}

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LearnForced => Some("learn-forced"),
        M::LearnNoDraw => Some("learn-no-draw"),
        M::EarthbendNoHaste => Some("earthbend-no-haste"),
        M::EarthbendNoReturn => Some("earthbend-no-return"),
        M::EarthbendReturnsUntapped => Some("earthbend-returns-untapped"),
        M::RecruitAnyDiscard => Some("recruit-any-discard"),
        M::RecruitNoToken => Some("recruit-no-token"),
        M::EndureCountersOnly => Some("endure-counters-only"),
        M::EndureNoCounters => Some("endure-no-counters"),
        M::EndureAbilityController => Some("endure-ability-controller"),
        M::RecruitReadsTheDraw => Some("recruit-reads-the-draw"),
        M::ForageSacrificesAny => Some("forage-sacrifices-any"),
        M::ForageExilesTwo => Some("forage-exiles-two"),
        M::ActivateBanIgnored => Some("activate-ban-ignored"),
        M::DetainKeepsAbilities => Some("detain-keeps-abilities"),
        M::DetainEndsThisTurn => Some("detain-ends-this-turn"),
        M::DetainFirstTargetOnly => Some("detain-first-target-only"),
        M::EvidenceAlwaysCollected => Some("evidence-always-collected"),
        M::EvidenceShortByOne => Some("evidence-short-by-one"),
        M::TieredTakesSeveral => Some("tiered-takes-several"),
        M::AwakenCountersLate => Some("awaken-counters-late"),
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LearnForced,
        &["701.48a"],
        &["a-real-learn-creature-may-be-declined-and-then-does-nothing"],
    ),
    (
        M::LearnNoDraw,
        &["701.48a"],
        &["a-real-learn-creature-may-discard-a-card-and-draws-one"],
    ),
    (
        M::LearnNoDraw,
        &["701.48"],
        &["a-real-learn-creature-may-discard-a-card-and-draws-one"],
    ),
    (
        M::EarthbendNoHaste,
        &["701.66a"],
        &["a-real-earthbend-makes-the-land-a-haste-creature-with-counters"],
    ),
    (
        M::EarthbendNoReturn,
        &["701.66a"],
        &[
            "a-real-earthbent-land-that-dies-returns-tapped",
            "a-real-earthbent-land-that-is-exiled-returns-tapped",
        ],
    ),
    (
        M::EarthbendReturnsUntapped,
        &["701.66a"],
        &["a-real-earthbent-land-that-dies-returns-tapped"],
    ),
    (
        M::RecruitAnyDiscard,
        &["701.70a"],
        &["a-real-recruit-after-a-counter-spell-discards-a-land-and-makes-no-soldier"],
    ),
    (
        M::RecruitNoToken,
        &["701.70a"],
        &["a-real-recruit-after-a-counter-spell-discards-a-nonland-and-makes-a-soldier"],
    ),
    (
        M::RecruitAnyDiscard,
        &["701.70"],
        &["a-real-recruit-after-a-counter-spell-discards-a-land-and-makes-no-soldier"],
    ),
    (
        M::EndureCountersOnly,
        &["701.63a"],
        &["a-real-endure-may-make-a-spirit-token-instead"],
    ),
    (
        M::EndureNoCounters,
        &["701.63a"],
        &["a-real-endure-may-put-its-counters-on-the-creature"],
    ),
    (
        M::EndureAbilityController,
        &["701.63a"],
        &[
            "a-real-endure-asks-the-player-who-took-the-creature-and-gives-them-the-token",
            "a-real-endure-lets-the-player-who-took-the-creature-put-the-counters",
            "a-real-endure-of-a-taken-creature-that-died-gives-its-last-controller-the-token",
        ],
    ),
    (
        M::ForageSacrificesAny,
        &["701.61a"],
        &["a-real-forage-creature-sacrifices-a-food-when-the-graveyard-is-short"],
    ),
    (
        M::ForageExilesTwo,
        &["701.61a"],
        &["a-real-forage-creature-exiles-three-graveyard-cards-and-returns-a-card"],
    ),
    (
        M::DetainKeepsAbilities,
        &["701.35a"],
        &["a-real-detain-holds-a-creature-until-the-detainers-next-turn"],
    ),
    (
        M::DetainKeepsAbilities,
        &["701.35"],
        &["a-real-detain-holds-a-creature-until-the-detainers-next-turn"],
    ),
    (
        M::ActivateBanIgnored,
        &["606.1"],
        &["a-real-aura-bars-activating-the-enchanted-creatures-abilities"],
    ),
    (
        M::DetainEndsThisTurn,
        &["701.35a"],
        &["a-real-detain-holds-a-creature-until-the-detainers-next-turn"],
    ),
    (
        M::DetainFirstTargetOnly,
        &["701.35a"],
        &["a-real-detain-up-to-two-targets-holds-both-creatures"],
    ),
    (
        M::EvidenceAlwaysCollected,
        &["701.59c"],
        &[
            "a-real-creature-spell-asks-for-no-evidence-one-below-its-total",
            "a-real-creature-spell-whose-evidence-was-kept-has-no-trigger",
            "a-real-instant-without-evidence-makes-an-artifact-a-creature",
            "a-real-sorcery-without-evidence-lets-each-opponent-choose",
            "a-real-trigger-only-taps-when-no-evidence-was-collected",
        ],
    ),
    (
        M::EvidenceShortByOne,
        &["701.59a", "701.59b"],
        &[
            "a-real-ability-that-collects-evidence-is-offered-only-while-its-total-is-there",
            "a-real-artifact-collects-evidence-and-each-opponent-gives-something-or-loses-life",
            "a-real-collect-evidence-exiles-graveyard-cards-of-enough-mana-value",
            "a-real-creature-spell-asks-for-no-evidence-one-below-its-total",
            "a-real-creature-spell-collects-exactly-its-evidence-and-its-trigger-knows",
            "a-real-evidence-ability-is-no-longer-offered-once-a-card-has-left-the-graveyard",
            "a-real-instant-shrinks-its-target-with-evidence-and-keeps-its-counters",
            "a-real-instant-without-evidence-makes-an-artifact-a-creature",
            "a-real-land-stays-a-land-when-the-evidence-taker-dies-first",
            "a-real-search-with-evidence-finds-a-creature-or-any-land",
            "a-real-search-without-evidence-finds-a-basic-land",
            "a-real-second-ability-collects-exactly-its-total-and-reads-the-type-as-it-resolves",
            "a-real-sorcery-speed-evidence-ability-is-not-offered-one-below-its-total",
            "a-real-tap-ability-beside-an-evidence-ability-untaps-another-permanent-and-takes-no-card",
            "a-real-tap-and-evidence-ability-keeps-its-target-when-the-graveyard-is-emptied",
            "a-real-trigger-offers-no-evidence-after-an-opponent-exiled-a-card",
            "a-real-ward-that-asks-for-evidence-counters-a-spell-one-below-its-total",
        ],
    ),
    (
        M::RecruitReadsTheDraw,
        &["701.70a"],
        &[
            "a-real-recruit-after-a-counter-spell-discards-a-land-and-makes-no-soldier",
            "a-real-recruit-after-a-counter-spell-discards-a-nonland-and-makes-a-soldier",
        ],
    ),
    (
        M::TieredTakesSeveral,
        &["702.183a"],
        &["a-real-tiered-spell-takes-one-mode-it-can-pay"],
    ),
    (
        M::AwakenCountersLate,
        &["702.113a"],
        &["an-awakened-land-takes-its-counters-before-it-is-a-creature"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LearnForced, "gx-front::lower::keyword_act"),
    (M::LearnNoDraw, "gx-front::lower::keyword_act"),
    (M::RecruitAnyDiscard, "gx-front::lower::keyword_act"),
    (M::RecruitNoToken, "gx-front::lower::keyword_act"),
    (M::EndureCountersOnly, "gx-front::lower::keyword_act"),
    (M::EndureNoCounters, "gx-front::lower::keyword_act"),
    (M::EndureAbilityController, "gx-front::lower::keyword_act"),
    (M::ForageSacrificesAny, "gx-front::lower::keyword_act"),
    (M::ForageExilesTwo, "gx-front::lower::keyword_act"),
    (M::DetainKeepsAbilities, "gx-front::lower::keyword_act"),
    (M::ActivateBanIgnored, "gx-front::lower::rule"),
    (M::DetainEndsThisTurn, "gx-front::lower::keyword_act"),
    (M::DetainFirstTargetOnly, "gx-front::lower::keyword_act"),
    (
        M::EvidenceAlwaysCollected,
        "gx-front::lower::lanes::paid_cast",
    ),
    (M::EvidenceShortByOne, "gx-front::lower::keyword_act"),
    (M::RecruitReadsTheDraw, "gx-compile::routine::value"),
    (M::TieredTakesSeveral, "gx-front::lower::spree"),
    (M::AwakenCountersLate, "gx-front::lower::keyword_act"),
];
