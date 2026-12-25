// group: EngMeasuredAbility + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_measured_ability`: engine points for
//! an activated ability that costs less by a measure (CR 602.2b, 601.2f,
//! 118.7a; `docs/rules/118-costs.md`). A variant is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngMeasuredAbility;
    /// The measure takes nothing off an activation (CR 601.2f, 602.2b).
    AbilityMeasureIgnored,
    /// The cards of every graveyard are counted, not those of the activator's
    /// own (CR 404.1).
    AbilityMeasureEveryGraveyard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AbilityMeasureIgnored, "ability-measure-ignored"),
    (
        M::AbilityMeasureEveryGraveyard,
        "ability-measure-reads-every-graveyard",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const YARD: &str = "a-real-ability-costs-less-for-each-creature-card-in-your-graveyard";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AbilityMeasureIgnored,
        &["118.7a"],
        &[
            YARD,
            "a-real-ability-costs-less-by-the-greatest-power-of-a-type-you-control",
            "a-real-ability-costs-less-for-each-counter-on-its-source",
            "a-real-ability-costs-less-for-each-creature-in-your-party",
            "a-real-ability-costs-less-for-each-large-creature-opponents-control",
            "a-real-ability-costs-less-for-each-basic-land-type-you-control",
        ],
    ),
    (M::AbilityMeasureEveryGraveyard, &["118.7a"], &[YARD]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::AbilityMeasureIgnored,
        "gx-core::control::activate::costs::reduce",
    ),
    (
        M::AbilityMeasureEveryGraveyard,
        "gx-core::control::activate::costs::reduce",
    ),
];
