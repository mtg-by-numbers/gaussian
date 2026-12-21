// group: ScnDiscardWords + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::scn_discard_words`: the wrong compile of
//! a scenario's own card table for the discard trigger words that name a seat
//! (CR 702.29c, 113.8): a branch in
//! `run::engine::program::cr2_objects::TRIGGERS`, taken while the table of a
//! stand-in scenario is built.

group! {
    ScnDiscardWords;
    /// "Whenever an opponent cycles a card" names no seat, so the row's
    /// controller cycling a card triggers it too (wrong, CR 702.29c, 113.8).
    OpponentCycleRowAnySeat,
}

const OWN: &str = "an-opponents-cycled-card-triggers-a-watcher-that-names-opponents";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] =
    &[(M::OpponentCycleRowAnySeat, &["702.29c"], &[OWN])];

pub const HOMES: &[(M, &str)] = &[(
    M::OpponentCycleRowAnySeat,
    "gx-scenario::run::engine::program::cr2_objects",
)];
