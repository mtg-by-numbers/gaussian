// group: OthersEnter + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::others_enter`: wrong engines for what others enter with: how many
//! counters, and what they are besides. Compiled in a debug build only.

group! {
    OthersEnter;
    /// A count of different values as something enters counts the objects (CR 205.3m).
    DistinctIsCount,
    /// Each opponent who lost life counts for all the times they did (CR 614.12, 102.3).
    LifeLossAddsUp,
    /// A permanent's effect on what enters doesn't see that it was cast from a hand (CR 601.2a).
    CastFromUnread,
    /// What a permanent makes of the others as they enter is left out (CR 614.1c).
    BecomesNothing,
    /// What an entering object is made brings no other effect on it (CR 616.1f).
    BecomesOnce,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DistinctIsCount, "enter-counted-distinct-is-count"),
    (M::LifeLossAddsUp, "enter-opponents-with-adds-up"),
    (M::CastFromUnread, "entry-grant-cast-unread"),
    (M::BecomesNothing, "entry-becomes-nothing"),
    (M::BecomesOnce, "entry-becomes-once"),
];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DistinctIsCount,
        &["205.3m"],
        &["a-faerie-enters-with-a-counter-for-each-creature-type-of-the-others"],
    ),
    (
        M::LifeLossAddsUp,
        &["614.12"],
        &["a-creature-enters-with-a-counter-for-each-opponent-who-lost-life-this-turn"],
    ),
    (
        M::CastFromUnread,
        &["601.2a"],
        &["a-creature-not-cast-from-its-players-hand-enters-with-two-counters"],
    ),
    (
        M::BecomesNothing,
        &["614.12"],
        &[
            "another-creature-enters-as-a-mutant-with-counters-for-a-real-masters-power",
            "two-tokens-enter-as-mutants-with-counters-of-a-real-master",
            "a-copy-enters-as-a-mutant-with-counters-of-a-real-master",
            "a-historic-permanent-enters-as-a-seven-seven-dinosaur-creature",
            "what-a-real-giant-makes-a-creature-enters-as-a-mutant-too",
            "four-tokens-of-a-doubled-pair-each-enter-as-a-mutant-of-a-real-master",
            "a-creature-that-asks-as-it-enters-is-a-mutant-of-a-real-master-after-the-answer",
        ],
    ),
    (
        M::BecomesOnce,
        &["616.1f"],
        &["what-a-real-giant-makes-a-creature-enters-as-a-mutant-too"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DistinctIsCount, "gx-core::act::entering"),
    (M::LifeLossAddsUp, "gx-core::act::entering::spell_fact"),
    (M::CastFromUnread, "gx-core::act::entering::grant"),
    (M::BecomesNothing, "gx-core::act::entering::grant"),
    (M::BecomesOnce, "gx-core::act::entering::grant"),
];
