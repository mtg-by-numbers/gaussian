// group: EngPartySize + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_party_size`: engine points for whose
//! creatures a party holds and how large it grows (CR 700.8, 700.8c;
//! `docs/rules/700-general.md`). A variant is a one-line wrong branch in
//! `gx-view` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngPartySize;
    /// A seat's party takes the role creatures of every seat, not only the
    /// ones it controls (CR 700.8).
    PartyReadsAnyController,
    /// The party stops growing at three, so four creatures never make it
    /// full (CR 700.8c).
    PartyFullAtThree,
    /// A spell that costs less for its caster's party takes nothing off
    /// (CR 601.2f, 700.8).
    ReductionByPartyIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PartyReadsAnyController, "party-reads-any-controller"),
    (M::PartyFullAtThree, "party-full-at-three"),
    (M::ReductionByPartyIgnored, "party-reduction-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PartyReadsAnyController,
        &["700.8"],
        &["a-real-party-counter-ignores-the-roles-opponents-hold"],
    ),
    (
        M::PartyFullAtThree,
        &["700.8c"],
        &["a-real-party-counter-with-four-roles-gains-for-each"],
    ),
    (
        M::ReductionByPartyIgnored,
        &["700.8"],
        &["a-real-party-cost-reduction-takes-one-generic-per-party-member"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PartyReadsAnyController, "gx-view::chars::party"),
    (M::PartyFullAtThree, "gx-view::chars::party"),
    (M::ReductionByPartyIgnored, "gx-core::control::cast::affinity"),
];
