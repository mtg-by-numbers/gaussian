//! `gx-scenario::run::engine::mutant::m1_t4`: the wrong engines of the
//! M1T-4 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.
//!
//! Its wrong engines are engine points: a one-line wrong branch in `gx-core`
//! behind `gx_state::mutant::on("name")`, turned on by `CoreEngine` for each
//! engine call (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

use super::hooks::Hooks;

group! {
    M1T4;
    /// A later target of an "up to N target" word may repeat an object an
    /// earlier target of the word chose (CR 601.2c): the word's taken
    /// targets are not read. Engine point `up-to-target-may-repeat` in
    /// `gx-core::control::cast::candidates::upto::taken`, and in `gx-core::control::cast::run::taken` for a
    /// word of X or any number of targets.
    UpToTargetMayRepeat,
    /// An "up to" target never lists `DONE`: every pick must be made (CR
    /// 601.2c). Engine point `up-to-done-not-offered` in
    /// `gx-core::control::cast::candidates::upto::offer_done`.
    UpToDoneNotOffered,
    /// Fixed multi-target castability does not require distinct candidates
    /// across a required continuation word (CR 115.3, 601.2c). Engine point
    /// `fixed-targets-castability-counts-repeats` in
    /// `gx-core::control::cast::candidates::feasible::joint::distinct_words`.
    FixedTargetsCastabilityCountsRepeats,
    /// A first target that would leave a later optional target with no
    /// candidate is not offered (CR 601.2c). Engine point
    /// `optional-later-target-strands-first` in
    /// `gx-core::control::cast::candidates::feasible::joint::listed_inner`.
    OptionalLaterTargetStrandsFirst,
    /// An "up to" target of a trigger or a spell with no candidate is asked,
    /// though its only answer leaves it unchosen (CR 115.6, 601.2c). Engine
    /// point `up-to-empty-target-asked` in `gx-core::control::cast::candidates::upto`,
    /// read by the trigger and the cast target stages.
    UpToEmptyTargetAsked,
    /// A place for a target of a player who is not in the game must be filled (wrong, CR 601.2c, 800.4a).
    AbsentPlayerTargetAsked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::UpToTargetMayRepeat, "up-to-target-may-repeat"),
    (M::UpToDoneNotOffered, "up-to-done-not-offered"),
    (
        M::FixedTargetsCastabilityCountsRepeats,
        "fixed-targets-castability-counts-repeats",
    ),
    (
        M::OptionalLaterTargetStrandsFirst,
        "optional-later-target-strands-first",
    ),
    (M::UpToEmptyTargetAsked, "up-to-empty-target-asked"),
    (M::AbsentPlayerTargetAsked, "absent-player-target-asked"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AbsentPlayerTargetAsked,
        &["601.2c", "603.3d"],
        &[
            "a-real-theft-is-not-cast-while-an-opponent-has-nothing-to-take",
            "a-real-horror-goads-for-the-opponents-still-in-the-game",
            "a-real-theft-between-two-players-has-one-target",
        ],
    ),
    (
        M::UpToEmptyTargetAsked,
        &["115.6", "601.2c", "602.2b"],
        &[
            "an-up-to-target-with-no-candidate-goes-on-to-the-next-target",
            "an-up-to-target-spell-with-no-candidate-left-asks-no-target",
            "a-real-up-to-x-target-word-with-no-target-left-asks-no-pick",
            "an-ability-asks-no-target-of-the-opponents-who-are-not-in-the-game",
            "an-ability-with-no-legal-object-for-an-up-to-one-target-asks-nothing",
        ],
    ),
    (
        M::UpToTargetMayRepeat,
        &["601.2c", "115.3"],
        &[
            "a-real-up-to-two-targets-word-chooses-each-object-once",
            "a-real-up-to-two-other-targets-word-never-repeats-the-first",
            "a-real-modal-up-to-two-targets-word-takes-zero-one-or-two",
            "a-real-six-target-spell-requires-six-distinct-creatures",
            "a-real-modal-two-target-mode-needs-two-distinct-creatures",
            "a-real-two-damage-recipient-spell-enforces-distinct-targets",
            "a-real-trigger-of-up-to-seven-targets-takes-each-chosen-and-no-more",
            "a-real-x-target-damage-spell-hits-creatures-and-players",
            "an-exact-x-target-of-a-divided-spell-is-not-offered-twice",
        ],
    ),
    (
        M::UpToDoneNotOffered,
        &["601.2c"],
        &[
            "a-real-up-to-two-targets-word-chooses-each-object-once",
            "a-real-up-to-two-targets-word-may-choose-none",
            "a-real-up-to-two-other-targets-word-may-choose-none",
            "a-real-modal-up-to-two-targets-word-takes-zero-one-or-two",
            "an-up-to-player-target-left-unchosen-names-no-player",
            "a-reflexive-up-to-one-target-is-offered-with-done-and-fights-the-one-chosen",
        ],
    ),
    (
        M::FixedTargetsCastabilityCountsRepeats,
        &["601.2c", "115.3"],
        &[
            "a-real-six-target-spell-requires-six-distinct-creatures",
            "a-real-modal-two-target-mode-needs-two-distinct-creatures",
        ],
    ),
    (
        M::OptionalLaterTargetStrandsFirst,
        &["601.2c"],
        &[
            "an-optional-second-target-with-no-candidate-leaves-the-first",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::UpToTargetMayRepeat,
        "gx-core::control::cast::candidates::upto",
    ),
    (
        M::UpToDoneNotOffered,
        "gx-core::control::cast::candidates::upto",
    ),
    (
        M::FixedTargetsCastabilityCountsRepeats,
        "gx-core::control::cast::candidates::feasible::joint",
    ),
    (
        M::OptionalLaterTargetStrandsFirst,
        "gx-core::control::cast::candidates::feasible::joint",
    ),
    (M::UpToEmptyTargetAsked, "gx-core::control::trigger::targets"),
    (
        M::AbsentPlayerTargetAsked,
        "gx-core::control::cast::candidates::upto",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
