// group: PaidExileLink + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::paid_exile_link`: wrong compile of an
//! optional payment that exiles a card beside a reader of the exiled card
//! (CR 607.2a). The variant is behind `gx_compile::toggle::on("name")`
//! ([`toggle`] names it).

group! {
    PaidExileLink;
    /// A card exiled to pay an optional single-object cost as an ability
    /// resolves is not linked to the reading ability, so nothing returns
    /// (wrong, CR 607.2a).
    PaidExileUnlinked,
}

/// No wrong compile is rule-wide: claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PaidExileUnlinked,
    &["607.2a"],
    &[
        "a-real-creature-exiled-to-pay-returns-when-the-permanent-leaves",
        "two-real-permanents-each-return-the-creature-exiled-to-pay",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::PaidExileUnlinked, "gx-compile::routine::linked")];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::PaidExileUnlinked => "paid-exile-unlinked",
    }
}
