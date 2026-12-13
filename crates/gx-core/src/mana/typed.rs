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
    let (spell, ability) = (admit >> SPELL & 1 != 0, admit >> ABILITY & 1 != 0);
    let a = mana::attr(key);
    // Both bits: an ability of a creature not on the battlefield (`admit::typed_source`),
    // paid only by the unit that pays an ability in any zone (`OF_TYPE_ABILITY`
    // alone). One bit: a spell, or an ability of a permanent.
    let creature = match (spell, ability) {
        (true, true) => a & mana::OF_TYPE == 0,
        (true, false) => true,
        (false, true) => {
            a & mana::OF_TYPE_ABILITY != 0
                && !gx_state::mutant::on("chosen-mana-ability-clause-dropped")
        }
        (false, false) => false,
    };
    if !creature || rank == 0 {
        return false;
    }
    if gx_state::mutant::on("chosen-mana-pays-any-creature") {
        return true;
    }
    if admit >> ALL & 1 != 0 {
        return true;
    }
    // The wrong engine reads the types chosen now, not the unit's own.
    if gx_state::mutant::on("chosen-mana-follows-source") {
        return (0..PLACES as u32).any(|i| admit >> (FIRST + WIDTH * i) & 0x7f != 0);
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
    if mana::of_type(mana::attr(key)) {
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
    if !mana::of_type(mana::attr(key)) {
        return Some(w);
    }
    let unnamed = rank == mana::MAX_RANK && gx_state::mutant::on("chosen-mana-unnamed-type-lost");
    if rank == 0 || rank > mana::MAX_RANK || unnamed {
        return None;
    }
    let k = mana::key(rank, mana::ty(key), mana::attr(key));
    Some(mana::word(k, ((w >> 16) & 0xff) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(rank: u8, attr: u8) -> u16 {
        mana::key(rank, 5, mana::OF_TYPE | attr)
    }

    /// Every bit range apart: a rank in each of the five places is found, one
    /// outside them is not, and the fixed list's bits (64 to 89) and the
    /// kind bits are no rank.
    #[test]
    fn each_place_holds_a_rank() {
        for place in 0..PLACES as u32 {
            let m = 1u128 << SPELL | 99u128 << (FIRST + WIDTH * place);
            assert!(admits(m, key(99, 0)), "place {place}");
            assert!(!admits(m, key(98, 0)));
        }
        // Bits 64 to 89 are the fixed list, whatever they hold.
        let fixed = (1u128 << SPELL) | ((1u128 << 26) - 1) << 64;
        for r in 1..=127 {
            assert!(!admits(fixed, key(r, 0)), "rank {r}");
        }
    }

    /// CR 106.6, 602.2b: a spell mask pays a spell, and an ability only when
    /// the unit is the ability kind; a mask with neither bit pays nothing.
    #[test]
    fn spell_and_ability_are_apart() {
        let spell = bits([7], false, false).unwrap();
        let ability = bits([7], false, true).unwrap();
        assert!(admits(spell, key(7, 0)) && admits(spell, key(7, mana::OF_TYPE_ABILITY)));
        assert!(!admits(ability, key(7, 0)));
        assert!(admits(ability, key(7, mana::OF_TYPE_ABILITY)));
        assert!(!admits(0, key(7, mana::OF_TYPE_ABILITY)));
        assert!(!admits(7u128 << FIRST, key(7, 0)), "no creature bit");
    }

    /// CR 109.2c, 602.2b: a unit of an ability in any zone (`OF_TYPE_ABILITY` alone) pays a spell,
    /// a permanent's ability and a card's ability off the battlefield (both kind bits); the unit
    /// of an ability on the battlefield only (`OF_TYPE` with it) and the spell unit pay no card's.
    #[test]
    fn an_any_zone_unit_alone_pays_an_ability_off_the_battlefield() {
        let any_zone = mana::key(7, 5, mana::OF_TYPE_ABILITY);
        let battlefield = key(7, mana::OF_TYPE_ABILITY);
        let spell_only = key(7, 0);
        let spell = bits([7], false, false).unwrap();
        let ability = bits([7], false, true).unwrap();
        let off = ability | 1u128 << SPELL;
        assert!(mana::of_type(mana::attr(any_zone)));
        for m in [spell, ability, off] {
            assert!(admits(m, any_zone));
        }
        assert!(admits(spell, battlefield) && admits(ability, battlefield));
        assert!(!admits(off, battlefield) && !admits(off, spell_only));
        assert!(
            !admits(off, mana::key(8, 5, mana::OF_TYPE_ABILITY)),
            "another type"
        );
    }

    /// CR 702.73a: every creature type admits a unit of any rank; an empty mask
    /// place never matches rank 0.
    #[test]
    fn all_types_admits_any_rank() {
        let m = bits([], true, false).unwrap();
        for r in [1, 64, 127] {
            assert!(admits(m, key(r, 0)));
        }
        assert!(!admits(bits([], false, false).unwrap(), key(1, 0)));
        assert!(!admits(m, key(0, 0)));
    }

    /// Five distinct ranks fit, a repeat counts once, a sixth is a stall.
    #[test]
    fn five_ranks_fit_and_a_sixth_does_not() {
        assert!(bits([1, 2, 3, 4, 5], false, false).is_some());
        assert!(bits([1, 1, 2, 0, 3, 4, 5, 5], false, false).is_some());
        assert!(bits([1, 2, 3, 4, 5, 6], false, false).is_none());
        assert!(bits([1, 2, 3, 4, 5, 6], true, false).is_some());
        let m = bits([127, 1, 2, 3, 4], false, false).unwrap();
        assert!(admits(m, key(127, 0)) && admits(m, key(4, 0)));
    }

    /// The placeholder takes the rank; no choice adds nothing; a plain word
    /// is untouched.
    #[test]
    fn the_placeholder_takes_the_rank() {
        let w = mana::word(key(1, 0), 2);
        let r = resolved(w, 42).unwrap();
        assert_eq!(mana::class(mana::key_of(r)), 42);
        assert_eq!(mana::attr(mana::key_of(r)) & mana::OF_TYPE, mana::OF_TYPE);
        assert_eq!(r >> 16, 2);
        assert_eq!(resolved(w, 0), None);
        let plain = mana::word(mana::key(3, 0, 0), 1);
        assert_eq!(resolved(plain, 0), Some(plain));
    }
}
