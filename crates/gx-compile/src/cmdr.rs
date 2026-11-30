//! `gx-compile::cmdr`: a commander's colour identity in program rows (CR
//! 903.4, 903.4f).
//!
//! A mana ability limited to its controller's commander identity carries
//! the bit of the colour it adds (`layout::AbilityRow::identity`); the
//! lowering makes no such ability yet, so every row carries 0. A face's
//! row carries its identity as a commander ([`identity`],
//! `layout::Row::identity`), which the program serves by card
//! (`Program::identity`); 0 until the cmdr family fills it here.

use gx_ir::card::Card;
use gx_ir::effect::Mana;

/// A face's colour identity as a commander, WUBRG bits (CR 903.4), for its
/// row (`layout::Row::identity`): 0 until the cmdr family fills it (from
/// `layout::identity`).
pub fn identity(c: &Card) -> u8 {
    let _ = c;
    0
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
        Mana::C => 0,
    }
}
