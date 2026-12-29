// group: CopiedWithMore + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::copied_with_more`: wrong engines for what a permanent has besides as it
//! enters: counters, an act and a keyword of a copy, and an ability under a condition. Compiled in a debug build only.

group! {
    CopiedWithMore;
    /// A permanent that enters as a copy with the counters of what it copies has none of them (CR 614.1c).
    CopyWithoutItsCounters,
    /// What happens when a permanent enters as a copy happens for the text it had before it copied another card, too (CR 707.9e).
    CopyWhenOfBothTexts,
    /// The object a permanent copied as it entered is taken for the permanent itself (CR 603.7c).
    CopyWhenNamesTheCopy,
    /// An ability a permanent enters with under a condition is there without it (CR 614.1c).
    EnterAbilityIfIgnored,
    /// What a permanent gains for the turn as it enters as a copy is lost (CR 614.1c).
    CopyGainsNothing,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopyWithoutItsCounters, "entry-copy-without-its-counters"),
    (M::CopyWhenOfBothTexts, "entry-copy-when-of-both-texts"),
    (M::CopyWhenNamesTheCopy, "entry-copy-when-names-the-copy"),
    (M::EnterAbilityIfIgnored, "enter-ability-if-ignored"),
    (M::CopyGainsNothing, "entry-copy-gains-nothing"),
];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CopyWithoutItsCounters, &["614.1c"], &["a-real-copy-has-the-counters-of-each-kind-that-the-copied-permanent-has", "a-real-copy-has-the-copied-counters-beside-those-of-the-copied-text"]),
    (M::CopyWithoutItsCounters, &["707.9e"], &["a-real-copy-of-a-copier-that-copies-nothing-has-the-counters-of-the-first", "a-real-copy-keeps-the-copied-counters-when-the-copied-permanent-leaves-with-its-player"]),
    (M::CopyWhenOfBothTexts, &["707.9e"], &["a-real-copy-that-copies-another-card-by-the-copied-text-exiles-neither"]),
    (M::CopyWhenNamesTheCopy, &["603.7c"], &["a-real-copy-of-a-card-in-a-graveyard-exiles-that-card-by-a-trigger", "a-real-wall-taps-what-it-copied-and-keeps-it-tapped-while-it-is-there"]),
    (M::EnterAbilityIfIgnored, &["702.33f"], &["a-real-creature-kicked-with-its-first-kicker-has-no-ability-of-the-second", "a-real-creature-kicked-with-its-first-kicker-alone-gives-no-life"]),
    (M::CopyGainsNothing, &["614.1c"], &["a-real-copy-of-a-card-put-there-from-the-library-this-turn-has-haste-for-the-turn"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyWithoutItsCounters, "gx-core::act::entering::copying"),
    (M::CopyWhenOfBothTexts, "gx-core::act::entering::copying"),
    (M::CopyWhenNamesTheCopy, "gx-core::trigger::repl_reflex"),
    (M::EnterAbilityIfIgnored, "gx-core::act::entering::own"),
    (M::CopyGainsNothing, "gx-core::act::entering::copying"),
];
