// group: EngHelp + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_help`: engine points for a part of a cost whose generic mana
//! permanents may be tapped for (CR 701.67a, 701.67b). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only. To add one: a variant, a
//! `POINTS` row, a `SCOPED` row, a `HOMES` row and the `on(..)` call site.

group! {
    EngHelp;
    /// Nothing is tapped to help to pay a waterbend cost: mana alone pays it (CR 701.67a). Engine point
    /// `helpers-forgotten`.
    HelpersForgotten,
    /// The permanents pay for any generic mana of the total cost, not for that of the waterbend cost alone
    /// (CR 701.67b). Engine point `waterbend-pays-any-generic`.
    WaterbendPaysAnyGeneric,
    /// A permanent that helps by improvise too counts towards the generic mana of the waterbend cost, which it
    /// need not pay (CR 701.67b). Engine point `waterbend-limits-what-improvises`.
    WaterbendLimitsWhatImprovises,
    /// The permanent whose ability costs {T} is tapped to help to pay for that ability first (CR 602.2b). Engine
    /// point `source-tapped-to-help-too`.
    SourceTappedToHelpToo,
    /// Nothing is tapped to help to pay what is asked for as something resolves (CR 701.67a, 118.12). Engine
    /// point `resolving-cost-takes-no-help`.
    ResolvingCostTakesNoHelp,
    /// Mana for abilities alone pays what is asked for as something resolves, which is no ability (CR 106.6).
    /// Engine point `resolving-cost-takes-mana-for-abilities`.
    ResolvingCostTakesManaForAbilities,
    /// A special action's cost, or one asked for as something resolves, is an ability's when it has a hybrid symbol
    /// (CR 106.6, 116.2b). Engine point `hybrid-cost-is-an-abilitys`.
    HybridCostIsAnAbilitys,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HelpersForgotten, "helpers-forgotten"),
    (M::WaterbendPaysAnyGeneric, "waterbend-pays-any-generic"),
    (M::WaterbendLimitsWhatImprovises, "waterbend-limits-what-improvises"),
    (M::SourceTappedToHelpToo, "source-tapped-to-help-too"),
    (M::ResolvingCostTakesNoHelp, "resolving-cost-takes-no-help"),
    (M::ResolvingCostTakesManaForAbilities, "resolving-cost-takes-mana-for-abilities"),
    (M::HybridCostIsAnAbilitys, "hybrid-cost-is-an-abilitys"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::HelpersForgotten, &["701.67a"], HELPED),
    (
        M::WaterbendPaysAnyGeneric,
        &["701.67b"],
        &[
            "waterbend-of-7d3a0216-beside-improvise-leaves-five-creatures-one-short",
            "waterbend-of-7d3a0216-is-paid-by-four-of-five-creatures",
        ],
    ),
    (
        M::WaterbendLimitsWhatImprovises,
        &["701.67b"],
        &["waterbend-of-7d3a0216-beside-improvise-lets-an-artifact-pay-the-other-generic-mana"],
    ),
    (
        M::SourceTappedToHelpToo,
        &["602.2b"],
        &[
            "waterbend-961f1883-is-paid-by-artifacts-and-creatures",
            "waterbend-a1230e78-is-paid-by-artifacts-and-creatures",
        ],
    ),
    (M::ResolvingCostTakesNoHelp, &["118.12"], RESOLVING),
    (
        M::ResolvingCostTakesManaForAbilities,
        &["106.6"],
        &[
            "waterbend-of-3d28886c-is-one-short-with-mana-for-abilities",
            "waterbend-ward-of-be922360-is-one-short-with-mana-for-abilities",
        ],
    ),
    (
        M::HybridCostIsAnAbilitys,
        &["106.6"],
        &[
            "a-real-gossips-mana-turns-up-a-creature-with-a-hybrid-disguise-cost",
            "a-real-peepers-mana-turns-up-a-creature-with-a-hybrid-disguise-cost",
            "a-real-zealots-mana-turns-up-a-creature-with-a-hybrid-disguise-cost",
            "mana-for-abilities-alone-does-not-offer-a-hybrid-turn-up",
            "mana-for-abilities-does-not-pay-a-hybrid-cost-asked-for-as-a-trigger-resolves",
            "mana-for-abilities-does-not-turn-up-a-hybrid-disguise",
        ],
    ),
];

/// A cost that is paid as something resolves, with permanents.
const RESOLVING: &[&str] = &[
    "waterbend-of-3d28886c-is-paid-by-an-artifact-that-taps-a-creature-for-mana",
    "waterbend-ward-of-be922360-is-paid-by-an-artifact-that-taps-a-creature-for-mana",
];

/// Boards where something is offered only because permanents pay for a waterbend cost.
const HELPED: &[&str] = &[
    "waterbend-100771fd-is-paid-by-artifacts-and-creatures",
    "waterbend-201b8936-is-one-short-with-nineteen",
    "waterbend-201b8936-is-paid-by-twenty-permanents",
    "waterbend-3d28886c-is-paid-by-creatures",
    "waterbend-520b2799-is-paid-by-artifacts-and-creatures",
    "waterbend-55adde23-is-one-short-where-a-helper-would-be-given-up",
    "waterbend-55adde23-is-paid-by-artifacts-and-creatures",
    "waterbend-646f9ad8-is-paid-by-artifacts-and-creatures",
    "waterbend-64acb083-is-paid-by-artifacts-and-creatures",
    "waterbend-82fefb82-is-paid-by-artifacts-and-creatures",
    "waterbend-8cf88fa8-is-paid-by-artifacts-and-creatures",
    "waterbend-961f1883-is-paid-by-artifacts-and-creatures",
    "waterbend-97369152-is-paid-by-artifacts-and-creatures",
    "waterbend-aeddfdc2-is-one-short-without-the-tapped-creature",
    "waterbend-aeddfdc2-is-paid-by-creatures-and-mana",
    "waterbend-c93bb65a-is-one-short-with-a-source-of-mana",
    "waterbend-c93bb65a-taps-a-source-of-mana-once",
    "waterbend-dfdcb451-is-paid-by-artifacts-and-creatures",
    "waterbend-of-12d91743-helpers-pay-no-coloured-symbol",
    "waterbend-of-12d91743-is-paid-by-five-helpers-beside-its-own-mana",
    "waterbend-of-2015f455-with-no-target",
    "waterbend-of-2015f455-with-one-target",
    "waterbend-of-2015f455-with-two-targets",
    "waterbend-ward-of-be922360-is-paid-by-artifacts-and-creatures",
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::HelpersForgotten, "gx-core::control::cast::convoke::grant"),
    (M::WaterbendPaysAnyGeneric, "gx-core::control::cast::convoke::grant"),
    (M::WaterbendLimitsWhatImprovises, "gx-core::control::cast::convoke::grant"),
    (M::SourceTappedToHelpToo, "gx-core::control::cast::convoke::grant"),
    (M::ResolvingCostTakesNoHelp, "gx-core::control::activate::cost_only"),
    (M::ResolvingCostTakesManaForAbilities, "gx-core::control::activate::cost_only"),
    (M::HybridCostIsAnAbilitys, "gx-core::control::activate::flex"),
];
