// group: CopyTrigger + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::copy_trigger`: the wrong engines of a
//! trigger on a spell copy put on the stack (CR 707.10, 603.2, [`POINTS`]).

group! {
    CopyTrigger;
    /// A copy put on the stack is heard by no copy trigger (CR 603.2, 707.10).
    CopyTriggerHearsNoCopy,
    /// "You" is the controller of the original spell, not of its copy
    /// (CR 707.10, 112.2).
    CopyTriggerForTheOriginalsController,
}

const COPY: &str = "a-trigger-on-cast-or-copy-hears-the-cast-and-the-copy";
const OTHER: &str = "a-copy-trigger-belongs-to-the-one-who-copies";

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopyTriggerHearsNoCopy, "copy-trigger-hears-no-copy"),
    (
        M::CopyTriggerForTheOriginalsController,
        "copy-trigger-for-the-originals-controller",
    ),
];

/// No mutation here is rule-wide: it applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::CopyTriggerHearsNoCopy, &["707.10"], &[COPY]),
    (M::CopyTriggerForTheOriginalsController, &["707.10"], &[OTHER]),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyTriggerHearsNoCopy, "gx-core::trigger::program"),
    (M::CopyTriggerForTheOriginalsController, "gx-core::trigger::program"),
];
