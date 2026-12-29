//! `gx-scenario::run::engine::mutant::m1p_behold`: the wrong engines of the
//! M1P-13a lane's behold cost (CR 701.4a). Each is an engine point: a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`,
//! turned on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only. To add one: a variant, a
//! `POINTS` row, a `SCOPED` row, a `HOMES` row and the `on(..)` call site.

use super::hooks::Hooks;

group! {
    M1pBehold;
    /// A behold cost reads the battlefield only, never its payer's hand
    /// (CR 701.4a). Engine point `behold-hand-unread`.
    BeholdHandUnread,
    /// A spell's behold cost reads the battlefield only, never its caster's
    /// hand (CR 701.4a). Engine point `cast-behold-no-hand`.
    CastBeholdNoHand,
    /// A spell's behold cost may behold the spell itself (CR 701.4a: a card
    /// in its caster's hand). Engine point `behold-counts-itself`.
    BeholdCountsItself,
    /// A resolving "you may behold" asks yes or no first and then the pick,
    /// not one pick list with `DONE` (CR 608.2d). Engine point
    /// `behold-asked-first`.
    BeholdAskedFirst,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BeholdHandUnread, "behold-hand-unread"),
    (M::CastBeholdNoHand, "cast-behold-no-hand"),
    (M::BeholdCountsItself, "behold-counts-itself"),
    (M::BeholdAskedFirst, "behold-asked-first"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BeholdHandUnread,
        &["701.4a"],
        &[
            "a-real-behold-takes-a-permanent-or-a-card-in-hand",
            "a-real-land-that-asks-to-behold-takes-a-permanent-or-a-card-in-hand",
        ],
    ),
    (
        M::CastBeholdNoHand,
        &["701.4a"],
        &[
            "a-real-behold-pays-a-spells-additional-cost",
            "a-real-counterspell-beholds-a-planeswalker-card-in-hand",
            "a-real-warrior-beholds-one-elf-and-is-paid-with-the-other",
            "a-real-knight-exiles-the-permanent-it-beheld-until-it-leaves",
            "a-real-knight-that-is-countered-leaves-the-beheld-card-in-exile",
            "a-real-merfolk-that-beheld-taps-and-stuns-as-it-enters",
            "a-real-sorcerer-deals-the-power-of-each-elemental-that-enters",
        ],
    ),
    (
        M::BeholdCountsItself,
        &["701.4a"],
        &["a-real-behold-never-beholds-the-spell-itself",
            "a-real-sorcerer-is-not-paid-by-the-one-creature-that-is-its-mana-too",
            "a-real-warrior-is-not-castable-without-an-elf-of-its-player",
        ],
    ),
    (
        M::BeholdAskedFirst,
        &["701.4a"],
        &[
            "a-real-behold-takes-a-permanent-or-a-card-in-hand",
            "a-real-behold-may-be-declined-with-done",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BeholdHandUnread, "gx-core::control::activate::costs::yard"),
    (M::CastBeholdNoHand, "gx-core::control::cast::costs"),
    (M::BeholdCountsItself, "gx-core::control::cast::costs"),
    (M::BeholdAskedFirst, "gx-core::exec::pay"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
