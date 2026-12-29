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
    &["701.59a", "701.59b"],
    &[
"a-real-artifact-collects-evidence-and-each-opponent-gives-something-or-loses-life",
"a-real-artifact-takes-two-of-four-cards-and-asks-for-evidence-it-can-count",
"a-real-attack-trigger-offers-its-evidence-and-takes-no-card-when-declined",
"a-real-collect-evidence-exiles-graveyard-cards-of-enough-mana-value",
"a-real-creature-gives-up-four-tokens-that-evidence-made",
"a-real-evidence-ability-is-no-longer-offered-once-a-card-has-left-the-graveyard",
"a-real-land-is-a-creature-while-the-evidence-taker-stays-tapped",
"a-real-land-stops-being-a-creature-as-the-evidence-taker-untaps",
"a-real-second-ability-collects-exactly-its-total-and-reads-the-type-as-it-resolves",
"a-real-second-ability-of-no-detective-is-offered-and-does-nothing",
"a-real-sorcery-speed-evidence-ability-is-not-offered-one-below-its-total",
"a-real-sorcery-speed-evidence-ability-is-not-offered-over-a-spell",
"a-real-tap-and-evidence-ability-keeps-its-target-when-the-graveyard-is-emptied",
"a-real-trigger-collects-exactly-its-evidence-and-not-a-second-time",
"a-real-trigger-collects-more-than-its-evidence-with-one-card-of-greater-mana-value",
],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::EvidenceCountsCards,
    "gx-core::control::activate::costs::evidence",
)];
