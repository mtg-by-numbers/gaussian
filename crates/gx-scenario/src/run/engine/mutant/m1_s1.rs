//! `gx-scenario::run::engine::mutant::m1_s1`: the wrong engines of the
//! M1S-1 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1S1;
    /// A cost that returns a permanent to its owner's hand exiles it, and one
    /// that exiles it returns it to hand (CR 400.3, 406.2 broken).
    MoveCostDestinationSwapped,
    /// A cost that moves the ability's own source leaves it on the
    /// battlefield (CR 118.3, 602.2b broken).
    MoveSelfCostStaysPut,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::MoveCostDestinationSwapped,
        &["602.2b"],
        &[
            "a-return-to-hand-cost-takes-a-permanent-you-control",
            "an-exile-cost-takes-a-permanent-you-control",
        ],
    ),
    (
        M::MoveSelfCostStaysPut,
        &["602.2b"],
        &[
            "return-the-source-to-its-owners-hand-as-a-cost",
            "exile-the-source-as-a-cost",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
