// group: M1pCouldProduce + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::m1p_could_produce`: the wrong lowering
//! of "any colour (or type) that a permanent could produce" (CR 106.7,
//! 602.5b). A variant is a one-line wrong branch in `gx-front` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`] names it).

group! {
    M1pCouldProduce;
    /// The ability lowers without its gate: every colour (type) is offered
    /// whatever the permanents read could make (wrong, CR 106.7).
    CouldProduceGateDropped,
    /// A "could produce" ability has no twin for nothing to produce: with no
    /// such type the source offers no ability at all (wrong, CR 106.7).
    CouldTwinDropped,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CouldProduceGateDropped,
        &["106.7"],
        &[
            "a-real-land-adds-a-colour-an-opponents-land-could-make",
            "a-real-land-ignores-its-controllers-own-lands",
            "a-real-pool-adds-a-type-a-land-you-control-could-make",
        ],
    ),
    (
        M::CouldTwinDropped,
        &["106.7"],
        &[
            "a-could-produce-source-with-no-type-to-produce-offers-the-ability-that-adds-none",
            "two-could-produce-lands-alone-offer-the-ability-that-adds-none",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CouldProduceGateDropped, "gx-front::lower::ability"),
    (M::CouldTwinDropped, "gx-compile::layout::split"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CouldProduceGateDropped => "could-produce-gate-dropped",
        M::CouldTwinDropped => "could-twin-dropped",
    }
}
