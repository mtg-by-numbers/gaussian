// group: GraveFaceDown + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::grave_face_down`: the engine points for the face-down cast of a graveyard card
//! under a permission that a cast uses up (`gx-core::control::cast::origin::top_permit::down`; CR 601.3e, 708.4).
//! Each is a cold wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points"),
//! compiled in a debug build only.

group! {
    GraveFaceDown;
    /// A face-down cast uses nothing up (wrong, CR 601.3e).
    GraveFaceDownUnspent,
    /// The permission is asked about the printed card, and the printed type is used up (wrong, CR 601.3e).
    GraveFaceDownReadsPrinted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GraveFaceDownUnspent, "grave-permit-face-down-unspent"),
    (M::GraveFaceDownReadsPrinted, "grave-permit-face-down-reads-printed"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GraveFaceDownUnspent,
        &["601.3e"],
        &[
            "a-real-disguise-land-cast-face-down-from-a-graveyard-uses-the-creature-allowance",
            "a-real-artifact-creature-cast-face-down-from-a-graveyard-leaves-the-artifact-allowance",
            "a-real-once-each-turn-creature-permission-is-used-by-a-face-down-cast",
            "two-real-graveyard-permissions-give-two-face-down-casts",
        ],
    ),
    (
        M::GraveFaceDownReadsPrinted,
        &["601.3e"],
        &[
            "a-real-disguise-land-cast-face-down-from-a-graveyard-uses-the-creature-allowance",
            "a-real-artifact-creature-cast-face-down-from-a-graveyard-leaves-the-artifact-allowance",
            "a-real-once-each-turn-creature-permission-is-used-by-a-face-down-cast",
            "a-real-permission-for-zombie-spells-does-not-cast-a-zombie-face-down-from-a-graveyard",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GraveFaceDownUnspent, "gx-core::control::cast"),
    (M::GraveFaceDownReadsPrinted, "gx-core::control::cast"),
];
