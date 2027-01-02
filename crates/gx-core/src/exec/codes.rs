//! `gx-core::exec::codes`: the operand codes of a `zone` operand (02 slot
//! table), split out of `exec` as a pure move.

/// Zone codes of a `zone` operand's low byte. Programs are seat-count free,
/// so a zone operand names a zone kind, and ops resolve it to the moved
/// card's owner's zone (CR 400.3); the order is 02-signature's `zone` bits.
pub mod zone_code {
    /// The owner's library.
    pub const LIBRARY: u8 = 0;
    /// The owner's hand.
    pub const HAND: u8 = 1;
    /// The battlefield.
    pub const BATTLEFIELD: u8 = 2;
    /// The owner's graveyard.
    pub const GRAVEYARD: u8 = 3;
    /// The stack.
    pub const STACK: u8 = 4;
    /// Exile.
    pub const EXILE: u8 = 5;
    /// The command zone.
    pub const COMMAND: u8 = 6;
    /// The owner's junkyard, a pile in the command zone (CR 718.6a): only the rules entry of
    /// `gx_view::repl_index::junkyard` names it.
    pub const JUNKYARD: u8 = 7;
}

/// Position codes of a `zone` operand's high byte (02 slot table).
pub mod position {
    /// Top (index 0).
    pub const TOP: u8 = 0;
    /// Bottom.
    pub const BOTTOM: u8 = 1;
    /// Shuffled into the library: the move, then a `Shuffle` (CR 401.3).
    pub const SHUFFLED_IN: u8 = 2;
    /// At the bottom in a random order (CR 401.4; `MOVE_SET` only, of
    /// cards already in their owner's library).
    pub const RANDOM: u8 = 4;
    /// Bit 4, with [`TOP`]: the members move in library order, each seat's
    /// top card first, not in slot order (`MOVE_SET` only, of cards in a
    /// library: a mill's order is the library's, CR 701.17a).
    pub const IN_LIBRARY_ORDER: u8 = 0x10;
    /// Bit 5, with [`TOP`] and exile (`MOVE_SET` only): the members are exiled face down
    /// and no player may look at them (CR 406.3).
    pub const FACE_DOWN: u8 = 0x20;
    /// "Nth from the top" (`MOVE` and `MOVE_SET`): `FROM_TOP | k`, `k` from 1 to
    /// 0x7F the number of cards above it; a library of `k` cards or fewer
    /// takes it on the bottom (CR 401.7).
    pub const FROM_TOP: u8 = 0x80;
    /// `BENEATH | r` (`MOVE` and `MOVE_SET`): as many cards above it as register `r` holds, 0 for the top.
    pub const BENEATH: u8 = 0x40;
    /// The register of [`BENEATH`].
    pub const REGISTER: u8 = 0x3F;
}

/// The zone number of zone code `code` for a card owned by `owner`.
pub(super) fn zone_of(code: u8, owner: usize, n: usize) -> Option<u8> {
    use gx_state::zone;
    Some(match code {
        zone_code::LIBRARY => zone::library(owner),
        zone_code::HAND => zone::hand(owner),
        zone_code::BATTLEFIELD => zone::battlefield(n),
        zone_code::GRAVEYARD => zone::graveyard(owner),
        zone_code::STACK => zone::stack(n),
        zone_code::EXILE => zone::exile(n),
        zone_code::COMMAND => zone::command(n),
        _ => return None,
    })
}
