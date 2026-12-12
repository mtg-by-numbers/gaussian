// group: Rules700Worn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_scn_700_worn`: the engine point for
//! the attachment-state read of "modified" (CR 700.9).

group! {
    Rules700Worn;
    /// An Aura counts toward "modified" whoever controls it, not only the
    /// permanent's own controller (wrong, CR 700.9).
    ModifiedIgnoresAuraController,
    /// A static whose scope reads attachment state is not walked again when
    /// only an attachment's slot is dirty (it phases, or changes controller):
    /// the host keeps its old membership (wrong, CR 611.3a, 700.9).
    StaticWornNotRewalked,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::ModifiedIgnoresAuraController,
        "modified-ignores-aura-controller",
    ),
    (M::StaticWornNotRewalked, "static-worn-not-rewalked"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ModifiedIgnoresAuraController,
        &["700.9"],
        &["a-modified-creature-has-a-counter-an-equipment-or-its-own-aura"],
    ),
    (
        M::StaticWornNotRewalked,
        &["700.9", "611.3a"],
        &[
            "an-equipped-static-follows-its-equipment",
            "a-modified-static-follows-counters-equipment-and-aura-control",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ModifiedIgnoresAuraController, "gx-view::chars"),
    (M::StaticWornNotRewalked, "gx-view::chars"),
];
