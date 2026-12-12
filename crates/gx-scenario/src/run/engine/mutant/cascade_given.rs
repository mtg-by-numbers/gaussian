// group: CascadeGiven + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cascade_given`: the wrong lowerings
//! (`gx_front::toggle`) of cascade given to the spells a player casts
//! (CR 702.85a, 702.85c).

group! {
    CascadeGiven;
    /// A static that gives cascade twice lowers to one cast trigger (wrong,
    /// CR 702.85c: each instance triggers on its own).
    CascadeGivenOnce,
    /// The given cascade reads the mana value of the permanent that gives it
    /// in place of the spell's (wrong, CR 702.85a: the spell's).
    CascadeGivenReadsTheGranter,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CascadeGivenOnce,
        &["702.85c"],
        &[
            "a-real-cascade-given-to-big-colourless-spells-triggers-twice",
            "a-real-countered-spell-given-cascade-still-triggers-twice",
        ],
    ),
    (
        M::CascadeGivenReadsTheGranter,
        &["702.85c"],
        &["a-real-cascade-given-to-big-colourless-spells-triggers-twice"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CascadeGivenOnce, "gx-front::lower::mech::kw3::cascade_given"),
    (M::CascadeGivenReadsTheGranter, "gx-front::lower::mech::kw3::cascade_given"),
];

/// The wrong-lowering toggle a variant turns on while the oracle card table is
/// built.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CascadeGivenOnce => "cascade-given-once",
        M::CascadeGivenReadsTheGranter => "cascade-given-reads-the-granter",
    }
}
