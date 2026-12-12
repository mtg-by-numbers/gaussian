// group: M1pEmblem + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::m1p_emblem`: the wrong lowerings of an
//! effect that gives its controller an emblem (CR 114.1, 114.4). A variant is
//! a one-line wrong branch in `gx-front` behind `toggle::on("name")`, turned
//! on while the scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    M1pEmblem;
    /// The effect lowers to one that makes no emblem (wrong, CR 114.1).
    RealEmblemNoneMade,
    /// The emblem's ability lowers to one that does nothing (wrong, CR 114.4).
    RealEmblemAbilityInert,
}

/// No wrong lowering is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong lowerings: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RealEmblemNoneMade,
        &["606.4"],
        &[
            "a-real-planeswalkers-static-emblem-outlives-its-maker",
            "a-real-planeswalkers-triggered-emblem-outlives-its-maker",
            "a-second-real-emblem-stacks-with-the-first",
        ],
    ),
    (
        M::RealEmblemAbilityInert,
        &["606.4"],
        &[
            "a-real-planeswalkers-static-emblem-outlives-its-maker",
            "a-real-planeswalkers-triggered-emblem-outlives-its-maker",
            "a-second-real-emblem-stacks-with-the-first",
        ],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RealEmblemNoneMade, "gx-front::lower::lanes::emblem"),
    (M::RealEmblemAbilityInert, "gx-front::lower::lanes::emblem"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::RealEmblemNoneMade => "emblem-none-made",
        M::RealEmblemAbilityInert => "emblem-ability-inert",
    }
}
