// group: EscapeYardCount + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::escape_yard_count`: the wrong engine of a
//! cast from the graveyard whose own cost exiles other cards of it, tested
//! against mana abilities that exile graveyard cards too (CR 702.138a, 601.2h,
//! 118.3; `gx_core::control::cast::list_help::hold`, #6426).

group! {
    EscapeYardCount;
    /// The listing holds back only the card cast from the graveyard, so the
    /// cards the escape cost exiles also pay a mana ability's exile: an escape
    /// cast the graveyard cannot pay both ways is listed (wrong, CR 702.138a,
    /// 601.2h, 118.3).
    EscapeExilesPayMana,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::EscapeExilesPayMana, "escape-exiles-pay-mana")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EscapeExilesPayMana,
    &["702.138a"],
    &["a-real-escape-cast-and-a-graveyard-mana-ability-exile-no-card-twice"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::EscapeExilesPayMana,
    "gx-core::control::cast::list_help::hold",
)];
