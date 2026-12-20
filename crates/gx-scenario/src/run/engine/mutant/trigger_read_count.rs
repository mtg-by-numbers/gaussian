// group: TriggerReadCount + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::trigger_read_count`: the wrong engine of
//! a spell's, an activated ability's or a trigger's number of targets read from the game (CR 603.3d,
//! 601.2c; docs/hld/16-scenarios.md).

group! {
    TriggerReadCount;
    /// An "up to X target" word asks every place the eight targets allow,
    /// whatever its count reads (CR 601.2c).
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
        // A trigger whose read word keeps the spread (beside another word's effect).
        "a-real-attack-trigger-goads-as-many-creatures-as-opponents-attacked",
        // A spell's or an activated ability's lone read word is a run word (#4344): its
        // read is `run-read-count-ignored`'s (group `run_word_reads`).
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::TriggerCountIgnored, "gx-core::control::trigger::count")];
