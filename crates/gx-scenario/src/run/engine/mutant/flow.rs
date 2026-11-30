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
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::IfIgnored, &["608.2c"]),
    (M::MayForced, &["608.2d", "603.5"]),
    (M::InterveningOnResolveOnly, &["603.4"]),
    (M::InterveningOnEventOnly, &["608.2a"]),
];
