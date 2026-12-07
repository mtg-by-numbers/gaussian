//! `gx-scenario::run::engine::mutant::rules_scn_615_unprev`: the engine point
//! for damage that can't be prevented (CR 615.12). A variant is a one-line
//! wrong branch in `gx-core::replace` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    Rules615Unprev;
    /// A damage row marked unpreventable is prevented like any other, so a
    /// shield or a static prevention takes its amount (wrong, CR 615.12,
    /// 615.12a).
    UnpreventableIsPrevented,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::UnpreventableIsPrevented, "unpreventable-prevented")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::UnpreventableIsPrevented,
    &["615.12", "615.12a"],
    &[
        "unpreventable-damage-leaves-a-shield-whole",
        "a-static-prevention-applies-once-to-unpreventable-damage",
        "a-real-spell-whose-damage-cant-be-prevented-ignores-a-prevention-effect",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::UnpreventableIsPrevented, "gx-core::replace")];
