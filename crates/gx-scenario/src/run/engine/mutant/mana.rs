//! `gx-scenario::run::engine::mutant::mana`: mutations for mana abilities
//! (w7-mana; CR 106.1, 106.4). Each is a wrong engine for a source with a
//! choice of colours: one that counts only its first ability, and one that
//! adds every colour from a single ability. A fixture, never a game.

family! {
    Mana;
    /// No flexible source; each counts its first ability (CR 106.1).
    FlexCountsFirstOnly,
    /// A `mana-choice` source has one ability adding every colour (CR 106.4).
    FlexPaysTwice,
    /// No ability is a mana ability: the 605.1a bit reads clear, so none
    /// pays during a cast (CR 605.3a, 601.2g).
    ManaBitIgnored,
    /// Every ability is a mana ability: one that moves a library card
    /// resolves at once, with no stack (CR 605.1a, 602.2a).
    AbilityWithoutStack,
}

/// This family's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ManaBitIgnored, &["605.3a", "601.2g"]),
    (M::AbilityWithoutStack, &["605.1a", "602.2a"]),
    (M::FlexCountsFirstOnly, &["106.1"]),
    (M::FlexPaysTwice, &["106.4"]),
];
