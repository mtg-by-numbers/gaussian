// group: ChosenAsItEnters + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::chosen_as_it_enters`: wrong engines for what is read of a choice made as a
//! permanent enters: a static ability of a word, counters counted by the choice, and the
//! hand of the opponent chosen. Compiled in a debug build only.

group! {
    ChosenAsItEnters;
    /// Every static ability of an anchor word applies, whatever word was chosen (CR 607.2f, 611.3a).
    StaticOfEveryWord,
    /// The counters counted by what is chosen as a permanent enters are counted without the choice (CR 607.2d).
    CountUnchosen,
    /// No replacement effect applies to the counters that a choice brings as a permanent enters (CR 616.1g).
    CountMeetsNothing,
    /// What enters as a copy does not count by the choice it is asked for (CR 707.5).
    CopyCountsNothing,
    /// Nobody looks at the hand of the opponent chosen as a permanent enters (CR 402.3, 701.20e).
    EntryLookSkipped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::StaticOfEveryWord, "static-of-every-word"),
    (M::CountUnchosen, "enter-count-choice-unread"),
    (M::CountMeetsNothing, "chosen-count-meets-nothing"),
    (M::CopyCountsNothing, "copied-choice-not-counted"),
    (M::EntryLookSkipped, "entry-look-skipped"),
];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::StaticOfEveryWord, &["611.3a"], &["a-real-siege-draws-for-combat-damage-by-its-first-word-and-gives-no-power", "two-real-sieges-each-have-the-ability-of-their-own-word"]),
    (M::CountUnchosen, &["607.2d"], &["a-real-plaque-has-a-counter-for-each-creature-of-the-type-chosen-for-it", "a-real-copy-of-a-plaque-chooses-its-own-type-and-counts-that", "a-real-tree-is-smaller-by-the-creatures-of-the-opponent-chosen-for-it", "a-real-tree-dies-of-the-counters-that-the-choice-brings", "a-real-copy-of-a-tree-is-smaller-by-the-creatures-of-the-opponent-chosen-for-the-copy"]),
    (M::CountMeetsNothing, &["616.1g"], &["a-doubler-of-counters-doubles-those-counted-by-the-real-choice"]),
    (M::CopyCountsNothing, &["707.5"], &["a-real-copy-of-a-plaque-chooses-its-own-type-and-counts-that", "a-real-copy-of-a-tree-is-smaller-by-the-creatures-of-the-opponent-chosen-for-the-copy"]),
    (M::EntryLookSkipped, &["402.3"], &["a-real-entry-look-then-a-chosen-name-reads-the-hand-and-the-ban", "a-real-entry-look-then-a-chosen-type-makes-spells-dearer", "a-real-entry-look-for-two-sources-each-chosen-type-tax-stacks", "a-real-entry-look-happens-for-each-card-entering-at-once-not-cast", "a-real-entry-look-happens-when-the-permanent-enters-as-a-copy", "a-real-entry-look-at-the-only-opponent-left-asks-not-whose-hand"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::StaticOfEveryWord, "gx-view::chars::scope::board"),
    (M::CountUnchosen, "gx-core::act::entering::retype"),
    (M::CountMeetsNothing, "gx-core::act::entering::retype"),
    (M::CopyCountsNothing, "gx-core::act::entering::copying"),
    (M::EntryLookSkipped, "gx-core::control::replace"),
];
