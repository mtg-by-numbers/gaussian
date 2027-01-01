//! `gx-core::mana::typed`: mana that pays only for creature spells of the type
//! its source chose (CR 106.6, 205.3m, 607.2d, 702.73a).
//!
//! A unit's key is class (8 bits), type (4), attributes (4). With the
//! attribute [`mana::OF_TYPE`] the class byte is the rank, 1 to 126, of a
//! creature type among the program's creature types (`Program::creature_rank`),
//! the type the unit's source had chosen when it added the unit: the limit
//! belongs to the mana and stays when the source leaves (CR 106.6). The rank
//! is no restriction class: [`kind`] is what a reader of classes asks.
//!
//! In a program that asks where mana came from (`Program::mana_sources`, CR 106.3) the top
//! `Program::typed_mana_asks` bits of the byte say which questions the source passed, and the rank has the rest
//! ([`with_source`], [`source`]).
//!
//! A payment's `admit` mask (`crate::control::admit`) has 128 bits for such a
//! program: bits 64 to 86 the fixed list (at most 23 entries; 17 beside rows of `Program::typed_mana`, which have
//! the last six: whether what is paid is what row `k` says, and whether it is that whatever its type), bits 87 to 89 how many bits of a class byte
//! are answers ([`asks`]), bits 90 to 124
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
/// The first of the three mask bits that say how many bits of a class byte are answers.
const ASKS: u32 = 87;
/// The most answer bits that leave a rank places (`Program::typed_mana_asks`).
pub const ASKS_MAX: u8 = 5;
/// The most rows `Program::mana_only` may have beside such mana.
pub const FIXED_MAX: usize = 23;

/// The first of the mask bits of the rows of `Program::typed_mana`, two each.
const ROWS_AT: u32 = 81;
/// [`FIXED_MAX`] beside rows of `Program::typed_mana`.
pub const FIXED_BESIDE_ROWS: usize = (ROWS_AT - 64) as usize;

/// The mask bits of row `k` of `Program::typed_mana`: what is paid is what the row says but for its type (`with`),
/// or is it whatever its type (`any`).
pub const fn row_bits(k: usize, with: bool, any: bool) -> u128 {
    (with as u128 | (any as u128) << 1) << (ROWS_AT + 2 * k as u32)
}

/// The greatest rank beside `asks` answer bits.
#[must_use]
pub const fn max_rank(asks: u8) -> u8 {
    if asks == 0 {
        mana::MAX_RANK
    } else {
        u8::MAX >> asks
    }
}

/// The rank, beside `asks` answer bits, of the mana of a source that chose no type: it is there, and pays for
/// nothing (ruling of 2022-02-18).
#[must_use]
pub const fn no_type(asks: u8) -> u8 {
    max_rank(asks)
}

/// The rank of every creature type that no card names.
#[must_use]
pub const fn unnamed(asks: u8) -> u8 {
    max_rank(asks) - 1
}

/// The mask bits that say a class byte has `asks` answer bits.
pub const fn asks(asks: u8) -> u128 {
    (asks as u128 & 7) << ASKS
}

/// What a reader of classes sees of `key`: its class byte, or for a unit of a chosen type, whose byte is a rank and
/// answers, a class that is restricted and no rider (127).
#[inline]
#[must_use]
pub const fn kind(key: u16) -> u8 {
    if mana::of_type(mana::attr(key)) {
        127
    } else {
        mana::class(key)
    }
}

/// Mana word `w` of a chosen type whose source passed the questions `from` (CR 106.3), `None` when the byte has no
/// place for them (`asks` 0).
#[must_use]
pub const fn with_source(w: u32, from: u8, asks: u8) -> Option<u32> {
    if from == 0 {
        return Some(w);
    }
    if asks == 0 || from as u32 >> asks != 0 {
        return None;
    }
    Some(w | (from as u32) << (8 - asks as u32))
}

/// The questions that the source of a unit of `key`, of a chosen type, passed.
#[must_use]
pub const fn source(key: u16, asks: u8) -> u8 {
    if asks == 0 {
        0
    } else {
        mana::class(key) >> (8 - asks)
    }
}

/// Whether a unit of `key` (attribute [`mana::OF_TYPE`] set) is admitted by
/// `admit`: the payment is a creature spell, or an ability of a creature when
/// the unit also pays abilities, and that creature has the unit's type or
/// every creature type (CR 106.6, 205.3m, 702.73a, 602.2b). For a unit of a row
/// ([`mana::typed_row`]) `admit` says whether the payment is what the row names.
#[cold]
#[inline(never)]
pub fn admits(admit: u128, key: u16) -> bool {
    let asks = (admit >> ASKS & 7) as u8;
    let rank = mana::class(key) & max_rank(asks);
    let (spell, ability) = (admit >> SPELL & 1 != 0, admit >> ABILITY & 1 != 0);
    let a = mana::attr(key);
    // Both bits: an ability of a creature not on the battlefield (`admit::typed_source`),
    // paid only by the unit that pays an ability in any zone (`OF_TYPE_ABILITY`
    // alone). One bit: a spell, or an ability of a permanent.
    let creature = match (spell, ability) {
        _ if let Some(k) = mana::typed_row(a) => {
            let row = usize::from(k);
            if admit & row_bits(row, false, true) != 0 {
                return true;
            }
            admit & row_bits(row, true, false) != 0
        }
        (true, true) => a & mana::OF_TYPE == 0,
        (true, false) => true,
        (false, true) => {
            a & mana::OF_TYPE_ABILITY != 0
                && !gx_state::mutant::on("chosen-mana-ability-clause-dropped")
        }
        (false, false) => false,
    };
    if !creature || rank == 0 || rank == no_type(asks) {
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
    (0..PLACES as u32).any(|i| admit >> (FIRST + WIDTH * i) & 0x7f == u128::from(rank))
}

/// The mask bits of a creature spell, or of the ability of a creature (neither: `None`), whose
/// creature types are the ranks `ranks` (0 for no rank; duplicates once) or
/// every creature type (`all`). `None` when more than [`PLACES`] distinct ranks:
/// a capacity stall, never a guess.
pub fn bits(ranks: impl IntoIterator<Item = u8>, all: bool, kind: Option<u32>) -> Option<u128> {
    let mut out = kind.map_or(0, |bit| 1u128 << bit);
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
/// 0): nothing that pays ([`no_type`] is the rank of the unit itself).
pub fn resolved(w: u32, rank: u8) -> Option<u32> {
    let key = mana::key_of(w);
    if !mana::of_type(mana::attr(key)) {
        return Some(w);
    }
    let unnamed = rank == unnamed(0) && gx_state::mutant::on("chosen-mana-unnamed-type-lost");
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
        mana::key(rank, 5, mana::OF_TYPE | mana::GENERIC | attr)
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
        // Bits 64 to 86 are the fixed list, whatever they hold.
        let fixed = (1u128 << SPELL) | ((1u128 << FIXED_MAX) - 1) << 64;
        for r in 1..127 {
            assert!(!admits(fixed, key(r, 0)), "rank {r}");
        }
    }

    /// CR 106.6, 602.2b: a spell mask pays a spell, and an ability only when
    /// the unit is the ability kind; a mask with neither bit pays nothing.
    #[test]
    fn spell_and_ability_are_apart() {
        let spell = bits([7], false, Some(SPELL)).unwrap();
        let ability = bits([7], false, Some(ABILITY)).unwrap();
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
        let any_zone = mana::key(7, 5, mana::OF_TYPE_ABILITY | mana::GENERIC);
        let battlefield = key(7, mana::OF_TYPE_ABILITY);
        let spell_only = key(7, 0);
        let spell = bits([7], false, Some(SPELL)).unwrap();
        let ability = bits([7], false, Some(ABILITY)).unwrap();
        let off = ability | 1u128 << SPELL;
        assert!(mana::of_type(mana::attr(any_zone)));
        for m in [spell, ability, off] {
            assert!(admits(m, any_zone));
        }
        assert!(admits(spell, battlefield) && admits(ability, battlefield));
        assert!(!admits(off, battlefield) && !admits(off, spell_only));
        assert!(
            !admits(off, mana::key(8, 5, mana::OF_TYPE_ABILITY | mana::GENERIC)),
            "another type"
        );
    }

    /// CR 702.73a: every creature type admits a unit of any rank; an empty mask
    /// place never matches rank 0.
    #[test]
    fn all_types_admits_any_rank() {
        let m = bits([], true, Some(SPELL)).unwrap();
        for r in [1, 64, 126] {
            assert!(admits(m, key(r, 0)));
        }
        assert!(!admits(m, key(no_type(0), 0)), "no type at all");
        assert!(!admits(bits([], false, Some(SPELL)).unwrap(), key(1, 0)));
        assert!(!admits(m, key(0, 0)));
    }

    /// Five distinct ranks fit, a repeat counts once, a sixth is a stall.
    #[test]
    fn five_ranks_fit_and_a_sixth_does_not() {
        assert!(bits([1, 2, 3, 4, 5], false, Some(SPELL)).is_some());
        assert!(bits([1, 1, 2, 0, 3, 4, 5, 5], false, Some(SPELL)).is_some());
        assert!(bits([1, 2, 3, 4, 5, 6], false, Some(SPELL)).is_none());
        assert!(bits([1, 2, 3, 4, 5, 6], true, Some(SPELL)).is_some());
        let m = bits([126, 1, 2, 3, 4], false, Some(SPELL)).unwrap();
        assert!(admits(m, key(126, 0)) && admits(m, key(4, 0)));
    }

    /// CR 106.3, 106.6: beside answer bits the rank pays as it does alone, and the answers are read back; the unit
    /// is never a rider or plain to a reader of classes, and answers with no place are refused.
    #[test]
    fn a_unit_says_its_type_and_its_source() {
        for n in 1..=ASKS_MAX {
            for from in 0..1u8 << n {
                for rank in [1, unnamed(n)] {
                    let w = with_source(mana::word(key(rank, 0), 1), from, n).unwrap();
                    let k = mana::key_of(w);
                    assert_eq!((source(k, n), kind(k)), (from, 127));
                    let m = |r| bits([r], false, Some(SPELL)).unwrap() | asks(n);
                    assert!(
                        admits(m(rank), k) && !admits(m(rank - 1), k),
                        "{n} {from} {rank}"
                    );
                    assert!(crate::mana::admits(m(rank), k) && !crate::mana::admits(0, k));
                }
            }
        }
        assert_eq!(with_source(mana::word(key(1, 0), 1), 1, 0), None);
        assert_eq!(with_source(mana::word(key(1, 0), 1), 4, 2), None);
    }

    /// CR 106.6: a unit of a row pays what its own row says of its type, or what the row says whatever its type,
    /// with no kind bit, and always generic mana; the fixed list and the other rows say nothing of it.
    #[test]
    fn a_unit_of_a_row_reads_its_own_bits() {
        for k in 0..gx_prog::mana_only::TYPED_ROWS {
            let attr = gx_prog::mana_only::typed_attr(k as u8) as u8;
            assert_eq!(mana::typed_row(attr), Some(k as u8));
            assert!(mana::generic(attr) && mana::typed_row(attr | mana::GENERIC).is_none());
            let unit = mana::key(7, 5, attr);
            let of = |rank| bits([rank], false, None).unwrap();
            assert!(admits(of(7) | row_bits(k, true, false), unit));
            assert!(!admits(of(8) | row_bits(k, true, false), unit));
            assert!(admits(of(8) | row_bits(k, false, true), unit));
            assert!(!admits(of(7) | 1 << SPELL | 1 << ABILITY, unit));
            let other = (k + 1) % gx_prog::mana_only::TYPED_ROWS;
            assert!(!admits(of(7) | row_bits(other, true, true), unit));
            let fixed = ((1u128 << FIXED_BESIDE_ROWS) - 1) << 64;
            assert!(!admits(of(7) | fixed, unit));
        }
    }

    /// The placeholder takes the rank; no choice pays nothing; a plain word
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
