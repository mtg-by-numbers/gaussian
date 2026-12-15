// group: EngEvidence + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_evidence`: engine points for collect evidence
//! (CR 701.59a). Each is a wrong branch in `gx-core::control::activate::costs::evidence` or in
//! its lowering, behind `gx_state::mutant::on("name")` or `toggle::on("name")`; debug builds
//! only.

group! {
    EngEvidence;
    /// Each exiled card counts one toward the total, not its mana value (wrong, CR 701.59a).
    EvidenceCountsCards,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::EvidenceCountsCards, "evidence-counts-cards")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EvidenceCountsCards,
    &["701.59a"],
    &["a-real-collect-evidence-exiles-graveyard-cards-of-enough-mana-value"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::EvidenceCountsCards,
    "gx-core::control::activate::costs::evidence",
)];
