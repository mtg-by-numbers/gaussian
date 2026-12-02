// The bot view: one record per decision that every engine can build and every
// bot copy reads. Included by `canon.rs` as `mod view`; design in the
// portable-bot plan (section 1) and `docs/hld/12-state-blob.md`.
//
// This file imports nothing outside `core` and `super`, so standalone adapters
// can compile `canon.rs` directly. It is a plain `//` block (not `//!`)
// because `include!` cannot carry inner doc comments.
//
// # Contract
//
// Bytes are little endian with a `u16` count before every list. `hash` is
// `fnv1a64` over all of them.
//
// | # | Part | Encoding |
// |---|---|---|
// | 1 | projection | exactly `Projection::bytes`; the adapter sets `priority` to the answering seat |
// | 2 | version | `u8` = `VIEW_VERSION` = 1 |
// | 3 | seat | `u8`, the answering seat |
// | 4 | mulligans | `u8`, mulligans the answering seat took this game (0 in parity runs) |
// | 5 | hand | `u16` n, then n x `CardFacts { card: u16, mana_value: u8, types: u8 }` (4 bytes), ascending `card`: every card in the answering seat's hand |
// | 6 | castable | `u16` n, then n x `CardFacts`, ascending, no duplicates: the `a` of every CAST option whose card is not in `hand` |
// | 7 | perm | `u16` n (equal to the projection's battlefield count), then n x `PermFacts { power: i16, toughness: i16, types: u8, keywords: u8, status: u8, combat: u16 }` (9 bytes), in the projection's battlefield order |
// | 8 | declared | `u16` n, then n x `Pick { creature: u16, other: u16 }` (4 bytes), in pick order |
//
// Bit constants (modules `view_types`, `view_kw`, `view_status`):
//
// - `types`: LAND 0x01, CREATURE 0x02, ARTIFACT 0x04, ENCHANTMENT 0x08,
//   PLANESWALKER 0x10, INSTANT 0x20, SORCERY 0x40, BATTLE 0x80.
// - `keywords` (current, after every effect): FLYING 0x01, REACH 0x02,
//   DEATHTOUCH 0x04, MENACE 0x08, HASTE 0x10, DEFENDER 0x20; bits 6-7 zero.
// - `status`: ATTACKING 0x01, SICK 0x02 (not continuously controlled by its
//   controller since that player's most recent turn began, CR 302.6, whatever
//   its keywords); bits 2-7 zero.
// - `combat`: the defender ref (seat ref or the attacked object's ref) while
//   attacking, else `REF_NONE`.
// - `power`, `toughness`: current values (CR 208.3, after layers, CR 613),
//   clamped to `i16`.
//
// Facts file (`facts.tsv`, one per run, written by the driver, never
// committed): lines starting with `#` are comments (the first is
// `# facts/1 ...`); rows are `deck<TAB>index<TAB>mana_value<TAB>types` with
// `deck` the start line's deck string exactly, `index` a decimal deck index
// (expanded list, as the start file), `mana_value` decimal 0-255, `types` two
// lowercase hex digits. See `FactsRow::parse` and `dealt_index`.

use core::fmt;

use super::{
    ByteSink, FNV1A_OFFSET, HashSink, Projection, SliceSink, StartGame, dealt_pos, dealt_seat,
};

/// Bot view layout version (part 2).
pub const VIEW_VERSION: u8 = 1;

/// `types` bits of [`CardFacts`] and [`PermFacts`].
pub mod view_types {
    pub const LAND: u8 = 0x01;
    pub const CREATURE: u8 = 0x02;
    pub const ARTIFACT: u8 = 0x04;
    pub const ENCHANTMENT: u8 = 0x08;
    pub const PLANESWALKER: u8 = 0x10;
    pub const INSTANT: u8 = 0x20;
    pub const SORCERY: u8 = 0x40;
    pub const BATTLE: u8 = 0x80;
}

/// `keywords` bits of [`PermFacts`] (bits 6-7 stay zero).
pub mod view_kw {
    pub const FLYING: u8 = 0x01;
    pub const REACH: u8 = 0x02;
    pub const DEATHTOUCH: u8 = 0x04;
    pub const MENACE: u8 = 0x08;
    pub const HASTE: u8 = 0x10;
    pub const DEFENDER: u8 = 0x20;
}

/// `status` bits of [`PermFacts`] (bits 2-7 stay zero).
pub mod view_status {
    pub const ATTACKING: u8 = 0x01;
    pub const SICK: u8 = 0x02;
}

/// Static facts of one card, from the run's facts file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardFacts {
    pub card: u16,
    pub mana_value: u8,
    pub types: u8,
}

impl CardFacts {
    /// Serialised byte length of one entry.
    pub const BYTE_LEN: usize = 4;

    fn write_to(&self, sink: &mut impl ByteSink) {
        sink.put_u16(self.card);
        sink.put_u8(self.mana_value);
        sink.put_u8(self.types);
    }
}

/// Current facts of one battlefield permanent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermFacts {
    pub power: i16,
    pub toughness: i16,
    pub types: u8,
    pub keywords: u8,
    pub status: u8,
    pub combat: u16,
}

impl PermFacts {
    /// Serialised byte length of one entry.
    pub const BYTE_LEN: usize = 9;

    fn write_to(&self, sink: &mut impl ByteSink) {
        sink.put_bytes(&self.power.to_le_bytes());
        sink.put_bytes(&self.toughness.to_le_bytes());
        sink.put_u8(self.types);
        sink.put_u8(self.keywords);
        sink.put_u8(self.status);
        sink.put_u16(self.combat);
    }
}

/// One declaration pick already made: `(creature, defender)` for an attack,
/// `(blocker, attacker)` for a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    pub creature: u16,
    pub other: u16,
}

impl Pick {
    /// Serialised byte length of one entry.
    pub const BYTE_LEN: usize = 4;
}

/// The bot view of one decision (see the contract above).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotView<'a> {
    pub projection: Projection<'a>,
    pub seat: u8,
    pub mulligans: u8,
    pub hand: &'a [CardFacts],
    pub castable: &'a [CardFacts],
    pub perm: &'a [PermFacts],
    pub declared: &'a [Pick],
}

impl BotView<'_> {
    /// Exact byte length emitted by [`Self::bytes`].
    pub fn byte_len(&self) -> usize {
        self.projection.byte_len()
            + 3
            + 2
            + self.hand.len() * CardFacts::BYTE_LEN
            + 2
            + self.castable.len() * CardFacts::BYTE_LEN
            + 2
            + self.perm.len() * PermFacts::BYTE_LEN
            + 2
            + self.declared.len() * Pick::BYTE_LEN
    }

    fn write_to(&self, sink: &mut impl ByteSink) {
        self.projection.write_to(sink);
        sink.put_u8(VIEW_VERSION);
        sink.put_u8(self.seat);
        sink.put_u8(self.mulligans);
        sink.put_u16(self.hand.len() as u16);
        for c in self.hand {
            c.write_to(sink);
        }
        sink.put_u16(self.castable.len() as u16);
        for c in self.castable {
            c.write_to(sink);
        }
        sink.put_u16(self.perm.len() as u16);
        for p in self.perm {
            p.write_to(sink);
        }
        sink.put_u16(self.declared.len() as u16);
        for p in self.declared {
            sink.put_u16(p.creature);
            sink.put_u16(p.other);
        }
    }

    /// Writes the little-endian view into `out` and returns the number of
    /// bytes written, or `0` if `out` is smaller than [`Self::byte_len`].
    pub fn bytes(&self, out: &mut [u8]) -> usize {
        if out.len() < self.byte_len() {
            return 0;
        }
        let mut sink = SliceSink { out, pos: 0 };
        self.write_to(&mut sink);
        sink.pos
    }

    /// Returns the FNV-1a 64-bit hash of the view bytes without a buffer.
    pub fn hash(&self) -> u64 {
        let mut sink = HashSink(FNV1A_OFFSET);
        self.write_to(&mut sink);
        sink.0
    }
}

/// Error from [`FactsRow::parse`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FactsParseError {
    /// Fewer than four tab-separated columns.
    MissingColumn,
    /// More than four columns.
    ExtraColumn,
    /// Empty deck string.
    EmptyDeck,
    /// `index` is not a decimal `0..=65535`.
    BadIndex,
    /// `mana_value` is not a decimal `0..=255`.
    BadManaValue,
    /// `types` is not two lowercase hex digits.
    BadTypes,
}

impl fmt::Display for FactsParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::MissingColumn => "facts row has fewer than 4 columns",
            Self::ExtraColumn => "facts row has more than 4 columns",
            Self::EmptyDeck => "facts row has an empty deck",
            Self::BadIndex => "facts row index is not a decimal 0..=65535",
            Self::BadManaValue => "facts row mana_value is not a decimal 0..=255",
            Self::BadTypes => "facts row types is not two lowercase hex digits",
        };
        f.write_str(msg)
    }
}

/// One data row of a facts file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactsRow<'a> {
    pub deck: &'a str,
    pub index: u16,
    pub mana_value: u8,
    pub types: u8,
}

impl<'a> FactsRow<'a> {
    /// Parses one facts-file line (a trailing `\n` or `\r\n` is ignored).
    /// Returns `Ok(None)` for a blank line or a `#` comment.
    pub fn parse(line: &'a str) -> Result<Option<FactsRow<'a>>, FactsParseError> {
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim().is_empty() || line.starts_with('#') {
            return Ok(None);
        }
        let mut it = line.split('\t');
        let deck = it.next().ok_or(FactsParseError::MissingColumn)?;
        let index = it.next().ok_or(FactsParseError::MissingColumn)?;
        let mana_value = it.next().ok_or(FactsParseError::MissingColumn)?;
        let types = it.next().ok_or(FactsParseError::MissingColumn)?;
        if it.next().is_some() {
            return Err(FactsParseError::ExtraColumn);
        }
        if deck.is_empty() {
            return Err(FactsParseError::EmptyDeck);
        }
        let index = parse_decimal(index).ok_or(FactsParseError::BadIndex)?;
        let index = u16::try_from(index).map_err(|_| FactsParseError::BadIndex)?;
        let mana_value = parse_decimal(mana_value).ok_or(FactsParseError::BadManaValue)?;
        let mana_value = u8::try_from(mana_value).map_err(|_| FactsParseError::BadManaValue)?;
        let types = match types.as_bytes() {
            [hi, lo] => match (lower_hex(*hi), lower_hex(*lo)) {
                (Some(hi), Some(lo)) => (hi << 4) | lo,
                _ => return Err(FactsParseError::BadTypes),
            },
            _ => return Err(FactsParseError::BadTypes),
        };
        Ok(Some(FactsRow {
            deck,
            index,
            mana_value,
            types,
        }))
    }
}

/// Parses a non-empty run of ASCII digits (no sign) into a `u32`, `None` on
/// anything else or overflow.
fn parse_decimal(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u32>().ok()
}

fn lower_hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

/// Seat and deck index of the dealt ref `r` in `start`, or `None` when `r` is
/// not a dealt ref or the start file does not deal that card.
pub fn dealt_index(start: &StartGame, r: u16) -> Option<(u8, u16)> {
    let seat = dealt_seat(r)?;
    let pos = usize::from(dealt_pos(r)?);
    let s = start.seats().get(usize::from(seat))?;
    s.all_cards().get(pos).map(|&idx| (seat, idx))
}
