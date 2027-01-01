// group: TriggerReadCount + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::trigger_read_count`: the wrong engine of
//! a spell's, an activated ability's or a trigger's number of targets read from the game (CR 603.3d,
//! 601.2c; docs/hld/16-scenarios.md).

group! {
    TriggerReadCount;
    /// The number a word reads from the game never bounds its targets: after that many
    /// another one is still offered (CR 601.2c).
    TriggerCountIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::TriggerCountIgnored, "trigger-count-ignored")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TriggerCountIgnored,
    &["601.2c"],
    &[
        "a-real-trigger-chooses-as-many-targets-as-it-was-kicked",
        "a-real-attack-trigger-goads-as-many-creatures-as-opponents-attacked",
        "a-real-read-count-ability-destroys-nine-chosen-creatures",
        "a-real-activated-ability-chooses-as-many-targets-as-it-has-counters",
        "a-real-spell-chooses-as-many-targets-as-copies-of-it-are-buried",
        "a-real-divided-damage-among-any-number-of-targets-stops-at-the-amount",
        "a-real-divided-damage-ends-its-targets-at-an-amount-of-nine",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::TriggerCountIgnored, "gx-core::control::trigger::count")];
