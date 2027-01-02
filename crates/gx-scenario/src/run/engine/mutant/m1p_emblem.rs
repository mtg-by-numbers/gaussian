// group: M1pEmblem + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::m1p_emblem`: the wrong lowerings of an
//! effect that gives its controller an emblem (CR 114.1, 114.4). A variant is
//! a one-line wrong branch in `gx-front` or `gx-compile` behind `toggle::on("name")`, turned
//! on while the scenario's `oracle` card table is built ([`toggle`] names it).

group! {
    M1pEmblem;
    /// The effect lowers to one that makes no emblem (wrong, CR 114.1).
    RealEmblemNoneMade,
    /// The emblem's ability lowers to one that does nothing (wrong, CR 114.4).
    RealEmblemAbilityInert,
    /// The ability an emblem gives to lands works in the command zone, as the emblem's own do,
    /// so no land has it (wrong, CR 113.6, 114.4).
    LandAbilityWorksInCommand,
    /// The controller of the ability gets the emblem it gives to another player (wrong, CR 114.2).
    EmblemForItsMaker,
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
            "a-real-emblem-prevents-all-but-one-of-each-sources-damage",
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
    (
        M::LandAbilityWorksInCommand,
        &["611.3a", "113.7"],
        &[
            "a-real-emblem-gives-islands-an-ability-that-draws-a-card",
            "a-real-emblem-gives-mountains-an-ability-that-deals-damage",
        ],
    ),
    (
        M::EmblemForItsMaker,
        &["114.2"],
        &[
            "a-real-emblem-is-the-targeted-opponents-own",
            "a-real-emblem-copies-the-spells-of-the-player-who-got-it",
            "a-real-emblem-makes-each-attacker-of-its-owner-bigger",
        ],
    ),
];

/// The module each wrong lowering breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RealEmblemNoneMade, "gx-front::lower::lanes::emblem"),
    (M::RealEmblemAbilityInert, "gx-front::lower::lanes::emblem"),
    (M::LandAbilityWorksInCommand, "gx-compile::tokens"),
    (M::EmblemForItsMaker, "gx-compile::routine::emblem"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle` and
/// `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::RealEmblemNoneMade => "emblem-none-made",
        M::RealEmblemAbilityInert => "emblem-ability-inert",
        M::LandAbilityWorksInCommand => "emblem-given-ability-in-command",
        M::EmblemForItsMaker => "emblem-for-its-maker",
    }
}
