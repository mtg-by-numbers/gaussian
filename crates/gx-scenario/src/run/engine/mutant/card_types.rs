// group: CardTypes + HOMES + SCOPED + POINTS
//! Engine point: the card types among the cards in a graveyard (CR 611.3a,
//! 205.2a, 404.1, 709.4), behind `gx_state::mutant::on("name")` in a debug
//! build (docs/hld/16-scenarios.md, "Engine points").

group! {
    CardTypes;
    /// The static counts the cards in the graveyard, not the different card
    /// types among them (CR 205.2a).
    CardTypesCountsCards,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::CardTypesCountsCards, "card-types-counts-cards")];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CardTypesCountsCards,
    &["611.3a", "205.2a"],
    &["delirium-turns-on-at-the-fourth-card-type"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::CardTypesCountsCards, "gx-view::chars::scope")];
