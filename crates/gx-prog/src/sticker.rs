//! Sticker sheets as the program serves them (CR 123.2; [15](../../../docs/hld/15-everything-in.md), "Stickers").
//!
//! A sheet has ten stickers, numbered 0 to 9: three names, three of art, two abilities, two of a power and
//! toughness. Those from 6 on have a ticket cost, and static `number - 6` of the sheet is what each does.

use crate::table::name;

/// What a sticker is (CR 123.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A word of a name.
    Name,
    /// Art, which only marks the object.
    Art,
    /// One or more abilities.
    Ability,
    /// A power and toughness.
    Size,
}

/// The number of a sheet's first sticker with a ticket cost, its first ability sticker.
pub const FIRST_COST: u8 = 6;

/// The kind of the sticker with this number on its sheet.
pub const fn kind(number: u8) -> Kind {
    match number {
        0..=2 => Kind::Name,
        3..=5 => Kind::Art,
        6 | 7 => Kind::Ability,
        _ => Kind::Size,
    }
}

/// One sticker sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sheet {
    /// The words of each name sticker, one or two (0 for no second), by their ids among the program's words
    /// (CR 123.6, 123.6a).
    pub words: [[u16; 2]; 3],
    /// The ticket cost of each sticker from [`FIRST_COST`] on (CR 123.3c).
    pub tickets: [u8; 4],
    /// How many times each letter, A first, is on each name sticker (CR 123.6).
    pub letters: [[u8; 26]; 3],
    /// The power and the toughness on each of the two stickers from [`FIRST_SIZE`] on (CR 123.8).
    pub sizes: [[u8; 2]; 2],
}

/// The number of a sheet's first sticker of a power and toughness.
pub const FIRST_SIZE: u8 = 8;

/// How many times each letter of the alphabet is in `word`.
pub fn letters(word: &str) -> [u8; 26] {
    let mut out = [0; 26];
    for c in word.bytes().filter(u8::is_ascii_alphabetic) {
        if let Some(n) = out.get_mut(usize::from(c.to_ascii_uppercase() - b'A')) {
            *n += 1;
        }
    }
    out
}

/// What `COUNT_STICKERS` counts, in one word: what in the high byte, a number of its own in the low one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    /// The name stickers on an object.
    Names,
    /// The name stickers on it with that many letters or more.
    NamesOver(u8),
    /// The name stickers on it with that many letters or fewer.
    NamesUnder(u8),
    /// How often the letter at that place of the alphabet is on the name stickers on it.
    Letter(u8),
    /// How many of A, E, I, O, U and Y are on one name sticker.
    Vowels,
    /// The total power on the stickers of a power and toughness on what a player controls.
    Power,
    /// Their total toughness.
    Toughness,
}

impl Measure {
    /// The word of the op.
    pub const fn code(self) -> u16 {
        match self {
            Measure::Names => 0,
            Measure::NamesOver(n) => 0x100 | n as u16,
            Measure::NamesUnder(n) => 0x200 | n as u16,
            Measure::Letter(c) => 0x300 | c as u16,
            Measure::Vowels => 0x400,
            Measure::Power => 0x500,
            Measure::Toughness => 0x600,
        }
    }

    /// The measure of the word `w`.
    pub const fn of(w: u16) -> Option<Self> {
        let n = w as u8;
        Some(match w >> 8 {
            0 => Measure::Names,
            1 => Measure::NamesOver(n),
            2 => Measure::NamesUnder(n),
            3 => Measure::Letter(n),
            4 => Measure::Vowels,
            5 => Measure::Power,
            6 => Measure::Toughness,
            _ => return None,
        })
    }

    /// What sticker `number` of `sheet` adds to the count.
    pub fn adds(self, sheet: &Sheet, number: u8) -> u32 {
        let on = sheet.letters.get(usize::from(number));
        let size = number.checked_sub(FIRST_SIZE).map(usize::from);
        let size = size.and_then(|i| sheet.sizes.get(i));
        let long = |on: &[u8; 26]| on.iter().map(|&n| u32::from(n)).sum::<u32>();
        match self {
            Measure::Names => u32::from(on.is_some()),
            Measure::NamesOver(n) => u32::from(on.is_some_and(|x| long(x) >= u32::from(n))),
            Measure::NamesUnder(n) => u32::from(on.is_some_and(|x| long(x) <= u32::from(n))),
            Measure::Letter(c) => on
                .and_then(|x| x.get(usize::from(c)))
                .map_or(0, |&n| n.into()),
            Measure::Vowels => on.map_or(0, |x| {
                let there = |v: &&u8| x.get(usize::from(**v - b'A')).is_some_and(|&n| n != 0);
                b"AEIOUY".iter().filter(there).count() as u32
            }),
            Measure::Power => size.map_or(0, |s| s[0].into()),
            Measure::Toughness => size.map_or(0, |s| s[1].into()),
        }
    }
}

impl Sheet {
    /// What putting sticker `number` on an object costs in tickets (CR 123.3c).
    pub fn cost(&self, number: u8) -> u8 {
        let at = number.checked_sub(FIRST_COST).map(usize::from);
        at.and_then(|i| self.tickets.get(i)).copied().unwrap_or(0)
    }
}

/// The words of a card's name (CR 123.6a): what spaces separate, but no blank line.
pub fn split(name: &str) -> impl Iterator<Item = &str> {
    let blank = |w: &str| w.bytes().all(|b| b == b'_');
    name.split_whitespace().filter(move |w| !blank(w))
}

/// The words a name with stickers may have at most ([`joined`]).
pub const NAME_WORDS: usize = 31;

/// The name that is `words` in that order when no card of the program has it: the mark of a made name
/// ([`name::is_made`]) over the number of words (5 bits, [`words_of`]) and 23 bits of a hash, and
/// 32 bits more of that hash. Two such names are equal when their
/// words are; a walk that finds one number with two values beside it stops the game, so none is taken for another.
pub fn joined(words: &[u16]) -> (u32, u32) {
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    for &w in words {
        h = (h ^ u64::from(w)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h ^= h >> 29;
    }
    let n = (words.len() as u32 & 31) << 23;
    (name::MADE | n | (h >> 41) as u32, h as u32)
}

/// How many words the made name `n` has ([`joined`]).
pub const fn words_of(n: u32) -> usize {
    (n >> 23 & 31) as usize
}
