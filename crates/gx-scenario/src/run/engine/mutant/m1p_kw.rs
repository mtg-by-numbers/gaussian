//! `gx-scenario::run::engine::mutant::m1p_kw`: the wrong engines of the
//! M1P-12a lane (CR 702.73a, 604.3, 702.11d). Each is an engine point: a
//! one-line wrong branch behind `gx_state::mutant::on("name")`, turned on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points").

use super::hooks::Hooks;

group! {
    M1pKw;
    /// A changeling is every creature type only on the battlefield, not in
    /// the hand, graveyard or other zones (CR 702.73a, 604.3). Engine point
    /// `changeling-battlefield-only` in `gx-view::chars::base`.
    ChangelingBattlefieldOnly,
    /// "Hexproof from" blocks the targeting spells of the permanent's own
    /// controller too, not only an opponent's (CR 702.11d). Engine point
    /// `hexproof-from-ignores-controller` in `gx-core::target`.
    HexproofFromIgnoresController,
    /// A layer-6 grant of protection from a quality (an Aura's "enchanted
    /// creature has protection from artifacts") protects from nothing, so
    /// only the face's own filters count (CR 702.16a, 613.1f). Engine point
    /// `granted-protection-ignored` in `gx-view::chars::protect`.
    GrantedProtectionIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HexproofFromIgnoresController, "hexproof-from-ignores-controller"),
    (M::GrantedProtectionIgnored, "granted-protection-ignored"),
    (
    M::ChangelingBattlefieldOnly,
    "changeling-battlefield-only",
)];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ChangelingBattlefieldOnly,
        &["702.73a"],
        &["changeling-has-every-creature-type-in-all-zones"],
    ),
    (
        M::HexproofFromIgnoresController,
        &["702.11d"],
        &["hexproof-from-blocks-matching-opponent-spells"],
    ),
    (
        M::GrantedProtectionIgnored,
        &["702.16a", "613.1f"],
        &["a-granted-protection-from-a-quality-blocks-targeting-and-damage"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChangelingBattlefieldOnly, "gx-view::chars::base"),
    (M::HexproofFromIgnoresController, "gx-core::target"),
    (M::GrantedProtectionIgnored, "gx-view::chars::protect"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
