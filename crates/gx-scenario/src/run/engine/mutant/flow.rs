//! `gx-scenario::run::engine::mutant::flow`: mutations for the card-table
//! words `if`, `may` and `intervening` (w7-flow; CR 608.2c, 608.2d, 603.4,
//! 603.5, 608.2a). Each compiles the word wrongly (`program::flow`): the
//! condition computed but never jumped on, the step run without asking,
//! an intervening "if" tested only on resolution, or only when the event
//! occurs. A fixture, never a game.

group! {
    Flow;
    /// An `if` whose condition never skips its routine: the branch always
    /// runs (CR 608.2c: the instruction is followed as written, "if" and
    /// all).
    IfIgnored,
    /// A `may` step runs without asking its controller (CR 608.2d: the
    /// choice is made as the effect applies; 603.5: an optional triggered
    /// effect's choice is made on resolution).
    MayForced,
    /// An intervening "if" tested only on resolution, never when the event
    /// occurs: the ability triggers whatever the condition (CR 603.4).
    InterveningOnResolveOnly,
    /// An intervening "if" tested only when the event occurs, never again
    /// on resolution (CR 608.2a).
    InterveningOnEventOnly,
    /// An intervening "if" on "that player's" life total reads the trigger
    /// controller's life when the event occurs (CR 603.4, 119.1 broken).
    InterveningLifeReadsController,
    /// An intervening "if" on a total power counts the objects when the event
    /// occurs instead of adding their power (CR 603.4, 208.1 broken).
    InterveningPowerCountsObjects,
    /// An intervening "if" on what "that player" owns counts what the
    /// trigger's controller owns when the event occurs (CR 603.4 broken).
    InterveningCountReadsController,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::IfIgnored, &["608.2c"]),
    (M::MayForced, &["608.2d", "603.5"]),
    (M::InterveningOnResolveOnly, &["603.4"]),
    (M::InterveningOnEventOnly, &["608.2a"]),
];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::InterveningLifeReadsController,
        &["603.4"],
        &["an-intervening-if-reads-a-life-total-or-a-total-power"],
    ),
    (
        M::InterveningPowerCountsObjects,
        &["603.4"],
        &["an-intervening-if-reads-a-life-total-or-a-total-power"],
    ),
    (
        M::InterveningCountReadsController,
        &["603.4"],
        &["an-intervening-if-counts-the-cards-in-that-players-hand"],
    ),
];

impl super::Mutation {
    /// The [`Cond`](gx_prog::spell::Cond) kind an intervening "if" of kind
    /// `k` is tested by when its event occurs, as this engine reads it.
    pub(in crate::run::engine) fn intervening_kind(self, k: u8) -> u8 {
        use gx_prog::spell::cond;
        match (self, k) {
            (super::Mutation::InterveningLifeReadsController, cond::EVENT_LIFE) => cond::LIFE,
            (super::Mutation::InterveningPowerCountsObjects, cond::SUM_POWER_AT_LEAST) => cond::COUNT,
            (super::Mutation::InterveningCountReadsController, cond::EVENT_COUNT) => cond::COUNT,
            // CR 603.4: the declare attackers window read as always true.
            (super::Mutation::WindowNotChecked, cond::STEP) => cond::NONE,
            _ => k,
        }
    }
}
