// group: CrCompileDiscard + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_discard`: the wrong compiles
//! of a real card's discard trigger, "whenever an opponent discards a card",
//! "whenever you cycle a card" and "when you cycle this card" (CR 701.9a,
//! 702.29c, 702.29d, 113.6b), each a `toggle::on("name")` branch in
//! `gx-compile::discard` ([`toggle`] names it), turned on while the
//! scenario's `oracle` card table is built.

group! {
    CrCompileDiscard;
    /// The row's seat relation is dropped: a discard by any player triggers
    /// "whenever an opponent discards" and "whenever you cycle" (wrong, CR 603.2).
    DiscardRowAnySeat,
    /// A cycle row carries no cycle mark: a card discarded another way
    /// triggers "whenever you cycle a card" (wrong, CR 702.29c).
    CycleRowHearsAnyDiscard,
    /// A trigger on its own card's discard stays a battlefield row: it never
    /// triggers from the graveyard the card is put in (wrong, CR 113.6b).
    OwnDiscardRowOnBattlefield,
}

const OPPONENT: &str = "a-real-opponent-discard-watcher-hears-each-card-and-not-its-own-controller";
const WATCHERS: &str = "a-real-cycle-watcher-hears-a-cycled-card-and-not-a-plain-discard";
const CYCLED: &str = "a-real-card-triggers-from-the-graveyard-when-cycled-and-not-when-discarded";
const DISCARDED: &str = "a-real-card-triggers-from-the-graveyard-when-its-owner-discards-it";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::DiscardRowAnySeat, &["701.9a", "702.29c"], &[OPPONENT, WATCHERS]),
    (M::CycleRowHearsAnyDiscard, &["702.29c"], &[WATCHERS, CYCLED]),
    (M::OwnDiscardRowOnBattlefield, &["113.6b"], &[CYCLED, DISCARDED]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::DiscardRowAnySeat, "gx-compile::discard"),
    (M::CycleRowHearsAnyDiscard, "gx-compile::discard"),
    (M::OwnDiscardRowOnBattlefield, "gx-compile::discard"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DiscardRowAnySeat => "discard-row-any-seat",
        M::CycleRowHearsAnyDiscard => "cycle-row-hears-any-discard",
        M::OwnDiscardRowOnBattlefield => "own-discard-row-on-battlefield",
    }
}
