// group: DelayedPlayer + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::delayed_player`: wrong engines of a delayed
//! trigger's start and its kept player (CR 603.7b, 603.7c); debug builds only.

group! {
    DelayedPlayer;
    /// A delayed trigger made in an upkeep also runs at that upkeep, as if "the
    /// next turn's upkeep" were this one (wrong, CR 603.7b).
    NextUpkeepIsThisOne,
    /// The kept player is the trigger's controller, so the caster of the
    /// counterspell draws for both (wrong, CR 603.7c).
    TheCasterDrawsForBoth,
}

pub const POINTS: &[(M, &str)] = &[
    (M::NextUpkeepIsThisOne, "delayed-next-upkeep-is-this-one"),
    (M::TheCasterDrawsForBoth, "delayed-player-is-controller"),
];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NextUpkeepIsThisOne,
        &["603.7b"],
        &["a-countered-spells-controller-draws-up-to-two-at-the-next-upkeep-made-in-an-upkeep"],
    ),
    (
        M::TheCasterDrawsForBoth,
        &["603.7c"],
        &["a-countered-spells-controller-draws-up-to-two-at-the-next-upkeep"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::NextUpkeepIsThisOne, "gx-core::exec::delay"),
    (M::TheCasterDrawsForBoth, "gx-core::trigger"),
];
