//! The routine arguments of a `GAIN_INSTEAD` on a draw (CR 121.6, 614.11): its
//! player wins the game, or draws cards and loses life. A draw that becomes more
//! draws and nothing else is a `REPEAT`.

/// The player wins the game instead (CR 104.2b).
pub const WIN: u16 = 0xFFE;
/// The bit of cards drawn and life lost: the cards from bit 4, the life below it.
pub const AND_LOSE: u16 = 0x800;

/// The cards drawn and the life lost by argument `arg`, `None` for any other.
#[must_use]
pub const fn and_lose(arg: u16) -> Option<(u8, u8)> {
    if arg & AND_LOSE == 0 || arg >= WIN {
        return None;
    }
    Some(((arg >> 4 & 0x7F) as u8, (arg & 0xF) as u8))
}
