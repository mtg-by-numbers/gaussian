//! `gx-view::repl_index::program`: the affected and source filter codes that
//! name a compiled filter row instead of a fixed relation (CR 614.1, 615.1).
//!
//! A code with [`PROGRAM`] set names row `code & 0x3FFF` of the entry's card's
//! replacement filters (`Program::repl_filter`), tested on a cold arm by
//! `gx-core::replace::program_filter` once every fixed relation failed. With
//! [`PLAYER_BIT`] also set it is a player-only relation: no object passes it.
//! The fixed table (`super::filter`) ends at 28, so the ranges never meet.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md) ("Algorithms").

/// Bit 15: the code names a compiled filter row, or a player relation.
pub const PROGRAM: u16 = 0x8000;
/// Bit 14, with [`PROGRAM`]: a player-only relation.
pub const PLAYER_BIT: u16 = 0x4000;
/// Base code of a damage row whose recipients are objects and players in one
/// effect ([`union_parts`]): one entry, so it applies once to an event and to
/// every modified event that replaces it (CR 614.5).
pub const UNION_BASE: u16 = 0xD000;
/// Base code of a conditional replacement row (`Program::repl_cond`; CR 614.1, 615.1, 611.3a).
pub const COND_BASE: u16 = 0xE000;
/// The source's controller, as a player only (CR 109.5).
pub const PLAYER_YOU: u16 = 0xC000;
/// A player other than the source's controller, as a player only.
pub const PLAYER_OPPONENT: u16 = 0xC001;
/// Any player.
pub const PLAYER_ANY: u16 = 0xC002;
/// The source's controller, as a player only, while it is their turn (CR 102.1,
/// 500.1): "during your turn, prevent all damage that would be dealt to you".
pub const PLAYER_YOU_ACTIVE: u16 = 0xC003;
/// The source object itself, while its controller's turn it is (CR 102.1,
/// 500.1): "during your turn, prevent all damage that would be dealt to this
/// creature". No player passes it.
pub const SELF_ACTIVE: u16 = 0xC004;

/// Whether `f` is a program or player code.
#[inline(always)]
pub const fn is_program(f: u16) -> bool {
    f & PROGRAM != 0
}

/// The compiled filter row `f` names; `None` for a fixed code or a player relation.
#[inline(always)]
pub const fn row(f: u16) -> Option<u16> {
    if f & (PROGRAM | PLAYER_BIT) == PROGRAM {
        Some(f & !PROGRAM)
    } else {
        None
    }
}

/// The conditional replacement row `f` names (`Program::repl_cond`), else `None`.
#[inline(always)]
pub const fn cond_row(f: u16) -> Option<u16> {
    if f & COND_BASE == COND_BASE {
        Some(f & !COND_BASE)
    } else {
        None
    }
}

/// Whether `f` is a fixed relation under the player bit ([`PLAYER_YOU`] to [`SELF_ACTIVE`]).
#[inline(always)]
pub const fn is_player(f: u16) -> bool {
    f & 0xF000 == PROGRAM | PLAYER_BIT
}

/// The player code and the object code of a union code: [`UNION_BASE`], the
/// player relation's offset from [`PLAYER_YOU`] in bits 10 and 11, the object
/// code in bits 0 to 9 (bit 9 set: a compiled filter row).
#[inline]
pub const fn union_parts(f: u16) -> Option<(u16, u16)> {
    if f & 0xF000 != UNION_BASE {
        return None;
    }
    let object = f & 0x1FF;
    let object = if f & 0x200 != 0 {
        PROGRAM | object
    } else {
        object
    };
    Some((PLAYER_YOU + ((f >> 10) & 3), object))
}
