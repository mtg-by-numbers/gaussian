//! `gx-compile::cmdr`: a commander's colour identity in program rows (CR
//! 903.4, 903.4f).
//!
//! A mana ability limited to its controller's commander identity carries
//! the bit of the colour it adds (`layout::AbilityRow::identity`); the
//! lowering makes one ability per colour of an `AddManaChoice` with
//! `identity` (`routine::mana_choices`). A face's row carries its identity
//! as a commander ([`identity`], `layout::Row::identity`), which the
//! program serves by card (`Program::identity`) and the engine writes into
//! its owner's seat at setup.

use gx_ir::card::Card;
use gx_ir::effect::Mana;

/// A face's colour identity as a commander, WUBRG bits (CR 903.4), for its
/// row (`layout::Row::identity`): the colours of its cost and printed
/// symbols and what its abilities add, but never a choice of mana types
/// (`layout::identity`).
pub fn identity(c: &Card) -> u8 {
    crate::layout::identity(c)
}

/// The WUBRG bit of a mana type, W bit 0 to G bit 4 (as
/// `layout::identity`), 0 for colourless: the bit the commander identity
/// must have for a mana ability limited to it (CR 903.4f).
pub fn bit(m: Mana) -> u8 {
    match m {
        Mana::W => 1,
        Mana::U => 1 << 1,
        Mana::B => 1 << 2,
        Mana::R => 1 << 3,
        Mana::G => 1 << 4,
        // Prints no symbol (CR 903.4): never an identity bit.
        Mana::C | Mana::Chosen | Mana::Any => 0,
    }
}

/// The colour whose [`bit`] is `bit`.
pub fn colour(bit_of: u8) -> Option<Mana> {
    [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G]
        .into_iter()
        .find(|&m| bit(m) == bit_of)
}
