// group: CardSetColours + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::card_set_colours`: wrong compiles of a card whose
//! characteristic-defining ability sets its own colours (CR 604.3, 903.4). Both are wrong
//! branches in `gx-compile` behind `toggle::on("name")` ([`toggle`] names them).

group! {
    CardSetColours;
    /// The ability is dropped: the card has the colours of its cost (wrong, CR 604.3a).
    AbilityDropped,
    /// The colours the ability sets are left out of the card's colour identity (wrong,
    /// CR 903.4).
    OutsideIdentity,
}

/// The toggle name a wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AbilityDropped => "card-set-colours-dropped",
        M::OutsideIdentity => "card-set-colours-outside-identity",
    }
}

/// No wrong compile is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AbilityDropped,
        &["604.3a"],
        &["real-cards-set-their-own-colours-in-every-zone"],
    ),
    (
        M::OutsideIdentity,
        &["903.4"],
        &["colours-a-card-sets-for-itself-join-its-identity-in-a-deck"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AbilityDropped, "gx-compile::layout::colours"),
    (M::OutsideIdentity, "gx-compile::layout::colours"),
];
