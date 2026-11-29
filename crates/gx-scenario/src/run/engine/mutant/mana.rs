//! `gx-scenario::run::engine::mutant::mana`: mutations for mana abilities
//! (w7-mana; CR 106.1, 106.4). Each is a wrong engine for a source with a
//! choice of colours: one that counts only its first ability, and one that
//! adds every colour from a single ability. A fixture, never a game.

/// One wrong engine for mana sources with a choice of colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManaWord {
    /// No flexible source; each counts its first ability (CR 106.1).
    FlexCountsFirstOnly,
    /// A `mana-choice` source has one ability adding every colour (CR 106.4).
    FlexPaysTwice,
}
