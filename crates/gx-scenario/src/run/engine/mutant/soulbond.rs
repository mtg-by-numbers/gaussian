// group: Soulbond + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::soulbond`: wrong lowerings of soulbond, and engine points for
//! what a pair of creatures is and what ends it (CR 702.95; docs/hld/16-scenarios.md).
group! {
    Soulbond;
    /// A paired creature may be paired again (CR 702.95d).
    SoulbondTakesThePaired,
    /// A creature that enters is paired without asking (CR 702.95a).
    SoulbondNotOptional,
    /// Only the soulbond creature's own entering pairs it (CR 702.95a).
    SoulbondOwnEntryOnly,
    /// A creature that is gone as the trigger resolves is asked about all the same (CR 603.4, 702.95c).
    SoulbondAsksForTheGone,
    /// Every paired creature counts as the one the source is paired with (CR 702.95b).
    PairedWithAny,
    /// A pair lasts whoever controls the two creatures (CR 702.95e).
    PairSurvivesControl,
    /// A pair lasts when one of it is no creature any more (CR 702.95e).
    PairKeepsNoncreature,
    /// A pair lasts while one of it is phased out (CR 702.95e, 702.26f).
    PairReadWhileTheOtherIsGone,
    /// A pair that ended forms again as the creature comes back (CR 702.95e).
    PairComesBack,
    /// The object that takes the place of one of a pair is taken for it (CR 400.7).
    PairTagIgnoresTheObject,
    /// What a pair gives is not looked at again as the pair is made (CR 611.3a).
    StaticPairNotRewalked,
}

/// The toggle name a wrong lowering turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::SoulbondTakesThePaired => Some("soulbond-takes-the-paired"),
        M::SoulbondNotOptional => Some("soulbond-not-optional"),
        M::SoulbondOwnEntryOnly => Some("soulbond-own-entry-only"),
        M::SoulbondAsksForTheGone => Some("soulbond-asks-for-one-that-is-gone"),
        _ => None,
    }
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PairedWithAny, "paired-with-any"),
    (M::PairSurvivesControl, "pair-survives-control"),
    (M::PairKeepsNoncreature, "pair-keeps-noncreature"),
    (M::PairReadWhileTheOtherIsGone, "pair-read-while-the-other-is-gone"),
    (M::PairComesBack, "pair-comes-back"),
    (M::PairTagIgnoresTheObject, "pair-tag-ignores-the-object"),
    (M::StaticPairNotRewalked, "static-pair-not-rewalked"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::SoulbondTakesThePaired, &["702.95d"], &["a-copy-of-a-paired-creature-is-not-paired", "a-third-soulbond-creature-pairs-only-with-who-is-left"]),
    (M::SoulbondNotOptional, &["702.95a"], &["a-soulbond-creature-may-pair-with-a-creature-that-enters-later"]),
    (M::SoulbondOwnEntryOnly, &["702.95a"], &["a-soulbond-creature-may-pair-with-a-creature-that-enters-later"]),
    (M::SoulbondAsksForTheGone, &["702.95c"], &["a-pairing-does-nothing-when-either-creature-is-gone-as-it-resolves"]),
    (M::PairedWithAny, &["702.95b"], &["four-seats-each-have-a-soulbond-pair-that-shares-a-keyword", "a-copy-of-a-paired-creature-is-not-paired"]),
    (M::PairSurvivesControl, &["702.95e"], &["a-pair-ends-for-good-when-one-of-it-is-stolen-for-a-turn", "a-pair-ends-when-one-player-takes-both-of-it", "a-pair-ends-as-its-two-creatures-change-hands-together"]),
    (M::PairKeepsNoncreature, &["702.95e"], &["a-pair-ends-as-one-of-it-stops-being-a-creature"]),
    (M::PairReadWhileTheOtherIsGone, &["702.95e"], &["a-pair-ends-as-one-of-it-phases-out"]),
    (M::PairComesBack, &["702.95e"], &["a-pair-ends-as-one-of-it-phases-out"]),
    (M::PairTagIgnoresTheObject, &["400.7"], &["a-pair-is-over-within-the-spell-that-exiles-one-of-it"]),
    (M::StaticPairNotRewalked, &["702.95b"], &["a-soulbond-creature-may-pair-with-a-creature-that-enters-later"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SoulbondTakesThePaired, "gx-front::lower::mech::kw3::soulbond"),
    (M::SoulbondNotOptional, "gx-front::lower::mech::kw3::soulbond"),
    (M::SoulbondOwnEntryOnly, "gx-front::lower::mech::kw3::soulbond"),
    (M::SoulbondAsksForTheGone, "gx-front::lower::mech::kw3::soulbond"),
    (M::PairedWithAny, "gx-view::chars::pairs"),
    (M::PairSurvivesControl, "gx-core::control::pairs"),
    (M::PairKeepsNoncreature, "gx-core::control::pairs"),
    (M::PairReadWhileTheOtherIsGone, "gx-view::chars::pairs"),
    (M::PairComesBack, "gx-core::control::pairs"),
    (M::PairTagIgnoresTheObject, "gx-view::chars::pairs"),
    (M::StaticPairNotRewalked, "gx-view::derive::dynamic"),
];
