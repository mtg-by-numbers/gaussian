// group: EnteringOwnCondition + HOMES + SCOPED + POINTS
//! Engine points: a conditional static is read as an unconditional one as a permanent enters, its
//! own or one already there, or its condition counts the permanent itself (CR 614.12, 604.1); and
//! as a keyword's instances are counted (CR 702.25b).

group! {
    EnteringOwnCondition;
    /// The entering permanent's own static that holds only "as long as" a
    /// condition applies whatever the condition (wrong, CR 614.12, 604.1).
    EnteringOwnStaticConditionIgnored,
    /// The entering permanent's own static that holds only while it passes a
    /// test of itself (counters, CR 122.1) applies whatever the test (wrong,
    /// CR 614.12, 611.3a).
    EnteringOwnSourceFilterIgnored,
    /// Its own static "during your turn" applies on any player's turn as it enters (wrong, CR 614.12).
    OwnTurnUnreadAsItEnters,
    /// What others give an entering permanent is read without the counters it enters with (wrong, CR 614.12).
    EntryGrantOwnCountersUnread,
    /// The counters an object enters with by itself always come first, so that a grant which could be taken before
    /// them is never applied (wrong, CR 614.12, 616.1e).
    EntryOwnCountersAlwaysFirst,
    /// The permanent that enters counts itself, or its own entry, for its condition (wrong, CR 614.12).
    EnteringOwnConditionCountsItself,
    /// Its own effects on its types apply after those of all others, also of those that depend on
    /// them (wrong, CR 613.8a, 614.12).
    EnteringOwnTypesComeLast,
    /// A static of its own applies as it enters though an effect of another took the ability (wrong,
    /// CR 305.7, 614.12).
    EnteringOwnStaticOutlivesItsAbility,
    /// A static of a permanent already there is read without its condition as another enters
    /// (wrong, CR 614.12, 611.3a).
    EnteringMeetsAStaticWithoutItsCondition,
    /// The count of a keyword's instances takes a static as working whatever its condition (wrong,
    /// CR 611.3a, 702.25b).
    KeywordCountSkipsACondition,
}

pub const POINTS: &[(M, &str)] = &[
    (
        M::EnteringOwnStaticConditionIgnored,
        "entering-own-static-condition-ignored",
    ),
    (
        M::EnteringOwnSourceFilterIgnored,
        "entering-own-source-filter-ignored",
    ),
    (M::OwnTurnUnreadAsItEnters, "entering-own-turn-unread"),
    (
        M::EntryGrantOwnCountersUnread,
        "entry-grant-own-counters-unread",
    ),
    (
        M::EntryOwnCountersAlwaysFirst,
        "entry-own-counters-always-first",
    ),
    (
        M::EnteringOwnConditionCountsItself,
        "entering-own-condition-counts-itself",
    ),
    (M::EnteringOwnTypesComeLast, "entering-own-types-come-last"),
    (
        M::EnteringOwnStaticOutlivesItsAbility,
        "entering-own-static-outlives-its-ability",
    ),
    (
        M::EnteringMeetsAStaticWithoutItsCondition,
        "entering-meets-a-static-without-its-condition",
    ),
    (
        M::KeywordCountSkipsACondition,
        "keyword-count-skips-a-condition",
    ),
];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EnteringOwnStaticConditionIgnored,
        &["614.12"],
        &[
            "a-conditional-every-creature-type-is-read-with-its-condition-as-it-enters",
            "a-real-artifact-that-is-a-creature-with-three-artifacts-enters-untapped-as-the-second",
            "a-real-copy-of-an-artifact-that-is-a-creature-with-three-artifacts-enters-untapped-as-the-second",
            "a-real-planeswalker-that-is-a-creature-on-its-turn-enters-untapped-on-another-turn",
            "a-real-copy-of-a-planeswalker-that-is-a-creature-on-its-turn-enters-untapped-on-another-turn",
            "a-real-vehicle-that-is-a-creature-on-other-turns-enters-untapped-on-its-controllers-turn",
            "a-real-copy-of-a-vehicle-that-is-a-creature-on-other-turns-enters-untapped-on-its-controllers-turn",
            "a-real-artifact-that-is-a-creature-on-other-turns-gets-no-entry-counter-on-its-controllers-turn",
            "a-real-creature-that-is-a-bear-on-its-turn-enters-as-a-human-on-another-turn",
            "a-real-creature-that-is-a-dragon-after-two-entries-enters-as-a-human-as-the-first",
        ],
    ),
    (
        M::EnteringOwnSourceFilterIgnored,
        &["614.12"],
        &["an-artifact-that-is-a-creature-with-eight-counters-is-read-without-them-as-it-enters"],
    ),
    (
        M::OwnTurnUnreadAsItEnters,
        &["614.12"],
        &["a-real-copy-of-a-planeswalker-that-is-a-creature-on-your-turn-has-no-counter-on-another-turn"],
    ),
    (
        M::EntryGrantOwnCountersUnread,
        &["614.12"],
        &[
            "stand-in-fa43077b-creature-by-its-loyalty-counters-meets-a-grant",
            "stand-in-fa43077b-is-of-its-type-by-its-counters-as-a-grant-for-that-type-reads-it",
            "stand-in-fa43077b-whose-counters-wait-for-the-order-still-meets-a-grant",
            "stand-in-fa43077b-enters-tapped-by-an-opponents-permanent-and-still-meets-a-grant",
        ],
    ),
    (
        M::EntryOwnCountersAlwaysFirst,
        &["614.12"],
        &["stand-in-caeb39ee-is-a-land-by-its-counters-and-enters-as-a-creature-for-a-grant"],
    ),
    (
        M::EnteringOwnConditionCountsItself,
        &["614.12"],
        &[
            "a-real-artifact-that-is-a-creature-with-three-artifacts-enters-untapped-as-the-third",
            "a-real-creature-that-is-a-dragon-after-two-entries-enters-as-a-human-as-the-second",
            "a-real-god-enters-untapped-with-its-own-symbol-as-the-fifth",
            "a-real-god-with-its-own-symbol-as-the-fifth-gets-no-entry-counter",
            "a-real-god-cast-with-its-own-symbol-as-the-fifth-gets-no-entry-counter",
        ],
    ),
    (
        M::EnteringOwnStaticOutlivesItsAbility,
        &["614.12"],
        &["stand-in-db6174d7-is-no-swamp-under-an-effect-that-takes-its-ability-and-enters-untapped"],
    ),
    (
        M::EnteringOwnTypesComeLast,
        &["614.12"],
        &[
            "stand-in-fa43077b-gets-a-type-others-give-creatures-before-a-grant-for-that-type",
            "stand-in-813c19f5-gets-a-type-others-give-creatures-before-a-grant-for-that-type",
            "stand-in-813c19f5-is-an-artifact-by-what-others-make-of-creatures-and-enters-tapped",
            "stand-in-4fdbbec2-is-no-creature-and-so-no-artifact-by-what-others-make-of-creatures",
        ],
    ),
    (
        M::EnteringMeetsAStaticWithoutItsCondition,
        &["614.12"],
        &[
            "a-real-artifact-enters-untapped-while-the-permanent-that-makes-it-a-creature-on-its-turn-waits",
            "a-real-enchantment-enters-untapped-while-a-permanent-that-asks-for-five-has-three",
        ],
    ),
    (
        M::KeywordCountSkipsACondition,
        &["702.25b"],
        &["a-real-giver-of-flanking-that-is-not-red-keeps-giving-it-under-an-aura-that-strips-red-creatures"],
    ),
];
pub const HOMES: &[(M, &str)] = &[
    (
        M::EnteringOwnStaticConditionIgnored,
        "gx-core::act::entering::remove_all",
    ),
    (
        M::EnteringOwnSourceFilterIgnored,
        "gx-view::chars::scope::entered",
    ),
    (
        M::EnteringOwnConditionCountsItself,
        "gx-view::chars::scope::entered",
    ),
    (
        M::EnteringOwnStaticOutlivesItsAbility,
        "gx-core::act::entering::remove_all",
    ),
    (
        M::EnteringOwnTypesComeLast,
        "gx-core::act::entering::remove_all",
    ),
    (
        M::EnteringMeetsAStaticWithoutItsCondition,
        "gx-core::act::entering::remove_all",
    ),
    (
        M::OwnTurnUnreadAsItEnters,
        "gx-core::act::entering::remove_all",
    ),
    (
        M::EntryGrantOwnCountersUnread,
        "gx-core::act::entering::grant",
    ),
    (
        M::EntryOwnCountersAlwaysFirst,
        "gx-core::act::entering::grant",
    ),
    (
        M::KeywordCountSkipsACondition,
        "gx-core::trigger::keyword",
    ),
];
