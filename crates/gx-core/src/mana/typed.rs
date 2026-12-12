//! `gx-core::mana::typed`: mana that pays only for creature spells of the type
//! its source chose (CR 106.6, 205.3m, 607.2d, 702.73a).
//!
//! A unit's key is class (8 bits), type (4), attributes (4). With the
//! attribute [`mana::OF_TYPE`] the class byte is the rank, 1 to 127, of a
//! creature type among the program's creature types (`Program::creature_rank`),
//! the type the unit's source had chosen when it added the unit: the limit
//! belongs to the mana and stays when the source leaves (CR 106.6). The rank
//! is no restriction class, so it never looks like one and never like a rider
//! (classes 128 and up).
//!
//! A payment's `admit` mask (`crate::control::admit`) has 128 bits for such a
//! program: bits 64 to 89 the fixed list (at most 26 entries), bits 90 to 124
//! five ranks of 7 bits (the creature types of the spell or of the ability's
//! source, 0 for an empty place), bit 125 "a creature spell", bit 126 "an
//! ability of a creature", bit 127 "every creature type" (changeling, CR
//! 702.73a). [`admits`] is the one place that reads them.
//!
//! Cost: a game with no such mana never reaches this file: [`crate::mana::admits`]
//! tests the attribute only of a restricted unit, and the mask is built by a
//! cold function behind `Program::chosen_type_mana`.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_state::event::mana;

/// The bit of the first rank place of a mask.
pub const FIRST: u32 = 90;
/// The width of a rank place.
const WIDTH: u32 = 7;
/// The rank places of a mask.
pub const PLACES: usize = 5;
/// The mask bit of "a creature spell".
pub const SPELL: u32 = 125;
/// The mask bit of "an ability of a creature".
pub const ABILITY: u32 = 126;
/// The mask bit of "every creature type".
pub const ALL: u32 = 127;
/// The most entries `Program::mana_subtypes` may have beside such mana.
pub const FIXED_MAX: usize = 26;

/// Whether a unit of `key` (attribute [`mana::OF_TYPE`] set) is admitted by
/// `admit`: the payment is a creature spell, or an ability of a creature when
/// the unit also pays abilities, and that creature has the unit's type or
/// every creature type (CR 106.6, 205.3m, 702.73a, 602.2b).
#[cold]
#[inline(never)]
pub fn admits(admit: u128, key: u16) -> bool {
    let rank = u128::from(mana::class(key));
    let creature = admit >> SPELL & 1 != 0
        || (mana::attr(key) & mana::OF_TYPE_ABILITY != 0
            && admit >> ABILITY & 1 != 0
            && !gx_state::mutant::on("chosen-mana-ability-clause-dropped"));
    if !creature || rank == 0 {
        return false;
    }
    if gx_state::mutant::on("chosen-mana-pays-any-creature") {
        return true;
    }
    if admit >> ALL & 1 != 0 {
        return true;
    }
    (0..PLACES as u32).any(|i| admit >> (FIRST + WIDTH * i) & 0x7f == rank)
}

/// The mask bits of a creature spell, or of the ability of a creature, whose
/// creature types are the ranks `ranks` (0 for no rank; duplicates once) or
/// every creature type (`all`). `None` when more than [`PLACES`] distinct ranks:
/// a capacity stall, never a guess.
pub fn bits(ranks: impl IntoIterator<Item = u8>, all: bool, ability: bool) -> Option<u128> {
    let mut out = 1u128 << if ability { ABILITY } else { SPELL };
    if all {
        return Some(out | 1u128 << ALL);
    }
    let mut seen = [0u8; PLACES];
    let mut n = 0;
    for r in ranks.into_iter().filter(|&r| r != 0) {
        if seen.iter().take(n).any(|&s| s == r) {
            continue;
        }
        *seen.get_mut(n)? = r;
        out |= u128::from(r) << (FIRST + WIDTH * n as u32);
        n += 1;
    }
    Some(out)
}

/// The class byte of `key`, or 255 for a unit of `OF_TYPE`, whose class byte is a
/// rank and no restriction class.
pub fn class_or_max(key: u16) -> u8 {
    if mana::attr(key) & mana::OF_TYPE != 0 {
        u8::MAX
    } else {
        mana::class(key)
    }
}

/// The word `w` with the class byte of its [`mana::OF_TYPE`] placeholder
/// replaced by `rank`, the rank of the type its source chose (CR 607.2d); a word
/// with no such attribute is returned as it is. `None` for no choice (`rank`
/// 0): the source adds nothing (CR 106.5).
pub fn resolved(w: u32, rank: u8) -> Option<u32> {
    let key = mana::key_of(w);
    if mana::attr(key) & mana::OF_TYPE == 0 {
        return Some(w);
    }
    if rank == 0 || rank > mana::MAX_RANK {
        return None;
    }
    let k = mana::key(rank, mana::ty(key), mana::attr(key));
    Some(mana::word(k, ((w >> 16) & 0xff) as u8))
}
