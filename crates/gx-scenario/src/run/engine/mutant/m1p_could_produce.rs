// group: M1pCouldProduce + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::m1p_could_produce`: the wrong lowering
//! of "any colour (or type) that a permanent could produce" (CR 106.7,
//! 602.5b), and of an ability whose cost is paid one way of several (CR 602.2b).
//! A variant is a one-line wrong branch in `gx-front` behind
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
    /// An activated ability whose cost is paid one way of several has the first way
    /// alone (wrong, CR 601.2b, 602.2b).
    AbilityCostPaidTheFirstWay,
    /// A fixed-X ability that reads an exiled card lowers without its exile-existence gate
    /// (wrong, CR 107.3b, 602.2b).
    FixedXExileGateDropped,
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
    (
        M::AbilityCostPaidTheFirstWay,
        &["118.3", "602.2b"],
        &[
            "an-ability-costs-an-artifact-or-a-discard-and-the-card-is-discarded",
            "an-ability-costs-three-mana-or-one-red-to-deal-one-damage",
            "an-equip-ability-costs-three-mana-or-a-discard",
            "an-equip-ability-costs-two-mana-or-one-black",
        ],
    ),
    (
        M::FixedXExileGateDropped,
        &["602.2b"],
        &[
            "a-real-imprint-portal-fixes-x-to-exiled-mana-value",
            "a-real-imprint-foundry-fixes-x-to-exiled-creature-mv",
            "a-real-imprint-counts-each-card-still-exiled-and-no-card-that-left",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CouldProduceGateDropped, "gx-front::lower::ability"),
    (M::CouldTwinDropped, "gx-compile::layout::split"),
    (
        M::AbilityCostPaidTheFirstWay,
        "gx-compile::layout::split",
    ),
    (M::FixedXExileGateDropped, "gx-front::lower::activators"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CouldProduceGateDropped => "could-produce-gate-dropped",
        M::CouldTwinDropped => "could-twin-dropped",
        M::AbilityCostPaidTheFirstWay => "ability-cost-paid-the-first-way",
        M::FixedXExileGateDropped => "fixed-x-exile-gate-dropped",
    }
}
