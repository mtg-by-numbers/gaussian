// group: RulesSortG + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::rules_sort_g`: wrong engines and compile
//! toggle for the ids of CR 303, 400, 405, 502 and 903 proved in #4859, batch 7.
//! Engine points are one-line wrong branches behind `gx_state::mutant::on("name")`,
//! turned on for each engine call; compile toggles live behind `gx_compile::toggle::on`.
//! Compiled in a debug build only.

group! {
    RulesSortG;
    /// An Aura's enchant keyword drops its host card-type restriction and
    /// accepts any permanent (wrong, CR 303.4).
    AuraEnchantAnyPermanent,
    /// A cast-from-top haste grant checks whether the granting source is still
    /// on the battlefield at resolution, losing track of the spell cast this
    /// way when the source leaves (wrong, CR 400.7h).
    TopGrantNeedsSourceLive,
    /// A spell on the stack loses the card types of the card associated with
    /// it (wrong, CR 405.4).
    StackSpellLosesCardTypes,
    /// The day-and-night check runs at the draw step instead of during the
    /// untap step (wrong, CR 502.2).
    DayNightChecksAtDraw,
    /// Melding a non-commander permanent with its commander partner drops the
    /// commander marker from the resulting melded permanent (wrong, CR 903.3b).
    MeldDropsPartnerCommander,
    /// A melded commander put into the command zone takes every component
    /// there, not only the commander (wrong, CR 903.9c).
    MeldAllComponentsToCommand,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TopGrantNeedsSourceLive, "top-grant-needs-source-live"),
    (M::StackSpellLosesCardTypes, "stack-spell-loses-card-types"),
    (M::DayNightChecksAtDraw, "daynight-checks-at-draw"),
    (M::MeldDropsPartnerCommander, "meld-drops-partner-commander"),
    (M::MeldAllComponentsToCommand, "meld-all-components-to-command"),
];

/// The `gx_compile::toggle::on` name a compile-toggle variant turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::AuraEnchantAnyPermanent => Some("aura-enchant-any-permanent"),
        _ => None,
    }
}

/// No variant is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped variants: CR ids and the scenario file stems each must kill on
/// an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AuraEnchantAnyPermanent,
        &["303.4"],
        &["a-real-aura-enters-attached-to-what-it-may-enchant"],
    ),
    (
        M::TopGrantNeedsSourceLive,
        &["400.7h"],
        &["a-real-cast-from-top-grant-follows-the-spell-when-its-source-leaves"],
    ),
    (
        M::StackSpellLosesCardTypes,
        &["405.4"],
        &["a-real-spell-on-the-stack-has-its-cards-types-and-caster-as-controller"],
    ),
    (
        M::DayNightChecksAtDraw,
        &["502.2"],
        &["day-turns-to-night-in-the-untap-step-on-a-real-card"],
    ),
    (
        M::MeldDropsPartnerCommander,
        &["903.3b"],
        &["a-melded-commander-remains-its-owners-commander"],
    ),
    (
        M::MeldAllComponentsToCommand,
        &["903.9c"],
        &[
            "a-melded-commander-sent-home-leaves-its-other-half-in-the-hand",
            "a-melded-commander-first-sent-home-leaves-its-other-half-in-the-hand",
        ],
    ),
];

/// The module each variant breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AuraEnchantAnyPermanent, "gx-compile::keyword"),
    (
        M::TopGrantNeedsSourceLive,
        "gx-core::control::cast::origin::top_permit::grant",
    ),
    (M::StackSpellLosesCardTypes, "gx-view::chars::copy"),
    (M::DayNightChecksAtDraw, "gx-core::control::step"),
    (M::MeldDropsPartnerCommander, "gx-state::event::emit::pile"),
    (M::MeldAllComponentsToCommand, "gx-state::event::emit::pile"),
];
