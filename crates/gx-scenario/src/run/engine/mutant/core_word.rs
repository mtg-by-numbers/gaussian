//! `gx-scenario::run::engine::mutant::core_word`: the wrong engines of the
//! CORE-3 lane. A permanent that enters chooses between two words with no
//! rules meaning (CR 614.12b, 607.2f), and only the abilities preceded by the
//! chosen word function (CR 607.2m). One is an engine point where the choice is tested, the other changes
//! `program::cr2_status`'s links, so the lane needs no snapshot and no hook.
//!
//! - `AnchorIgnored`: every anchored ability functions whatever its object
//!   chose, so a word nothing chose still fires its trigger (CR 607.2m).
//! - `ChosenWordShared`: one choice serves every object, so two permanents
//!   that chose different words read the lowest word in play and the object
//!   that chose the other one keeps its abilities turned off (CR 607.2f: the
//!   choice is each object's own, CR 607.2m).

use super::hooks::Hooks;

group! {
    CoreWord;
    /// Every anchored ability functions whatever its object chose: a word
    /// nothing chose still fires its trigger (CR 607.2m).
    AnchorIgnored,
    /// One choice serves every object: each object reads the lowest word in
    /// play, not its own (CR 607.2f, 607.2m).
    ChosenWordShared,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[(M::ChosenWordShared, &["607.2f"])];

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(M::AnchorIgnored, "anchor-ignored")];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::AnchorIgnored,
    &["607.2m", "614.12c", "611.3a"],
    &[
        "an-anchored-trigger-follows-the-chosen-word",
        "a-chosen-anchor-word-ability-works-as-the-card-enters",
        "a-real-enchantment-has-only-the-ability-of-the-word-chosen",
        "a-real-enchantments-second-word-counts-deaths-and-returns-nothing",
        "a-real-siege-mills-by-its-first-word-and-gives-no-land-to-play",
    ],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnchorIgnored, "gx-core::trigger::cond"),
    (M::ChosenWordShared, "gx-core::chosen::chosen_word"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): both read the choice where the program is built, so no
/// earlier store is saved.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {}
