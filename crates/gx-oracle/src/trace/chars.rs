//! The `C` and `F` records: each permanent's layer results at a sync point.
//!
//! Included by `trace.rs` (`mod chars`), so this file imports nothing outside
//! `core` and `trace.rs`. Design: issue #5174 (lockstep layers); the sync point
//! is the one `S` names (`canon` "Projection").
//!
//! * `C\tg\tk\tchars-hash`: FNV-1a 64 over the bytes below.
//! * `F\tg\tk\tbytes-hex`: the same bytes, written by a verbose run only
//!   (the way `P` follows `S`).
//!
//! Bytes, little-endian: `n: u16`, then `n` entries sorted ascending by
//! `obj_ref`, each `obj_ref: u16`, `power: i16`, `toughness: i16`,
//! `types: u8`, `colours: u8` (8 bytes). The entries are the battlefield only:
//! a zone the partner may show printed values for is never compared. `types`
//! are the `view_types` bits of the BotView (CR 205.2a: land, creature,
//! artifact, enchantment, planeswalker, instant, sorcery, battle) and `colours`
//! the five colour bits W U B R G, 0x01 to 0x10 (CR 105.1), both after the
//! layers (CR 613.1d, 613.1e, 613.4). `power` and `toughness` are the values
//! after layer 7, 0 for an object with none (CR 208.3).
//!
//! Names (a face-down or copied permanent's name) never enter the bytes. A
//! `C` record is side data: it never enters a game's rolling digest
//! ([`is_digest_line`](super::is_digest_line) stays `D`, `S`, `E`) and is
//! written only by a run that asks for it. Keywords are a later change.

use core::fmt;

use super::{TraceError, ensure_end, next_field, parse_hex64, parse_u32};

/// One battlefield permanent's layer results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PermChars {
    pub obj_ref: u16,
    pub power: i16,
    pub toughness: i16,
    pub types: u8,
    pub colours: u8,
}

impl PermChars {
    /// Serialised byte length of one entry.
    pub const BYTE_LEN: usize = 8;
}

/// Byte length of [`chars_bytes`] for `n` entries.
pub const fn chars_byte_len(n: usize) -> usize {
    2 + n * PermChars::BYTE_LEN
}

/// Writes `entries` (sorted by `obj_ref`) into `out`, which must hold
/// [`chars_byte_len`] bytes; returns the count written, 0 when `out` is short.
pub fn chars_bytes(entries: &[PermChars], out: &mut [u8]) -> usize {
    let len = chars_byte_len(entries.len());
    if out.len() < len || entries.len() > usize::from(u16::MAX) {
        return 0;
    }
    out[..2].copy_from_slice(&(entries.len() as u16).to_le_bytes());
    for (i, e) in entries.iter().enumerate() {
        let dst = &mut out[2 + i * PermChars::BYTE_LEN..][..PermChars::BYTE_LEN];
        dst[..2].copy_from_slice(&e.obj_ref.to_le_bytes());
        dst[2..4].copy_from_slice(&e.power.to_le_bytes());
        dst[4..6].copy_from_slice(&e.toughness.to_le_bytes());
        dst[6] = e.types;
        dst[7] = e.colours;
    }
    len
}

/// FNV-1a 64 over [`chars_bytes`], without the buffer.
pub fn chars_hash(entries: &[PermChars]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(PRIME);
        }
    };
    eat(&(entries.len() as u16).to_le_bytes());
    for e in entries {
        eat(&e.obj_ref.to_le_bytes());
        eat(&e.power.to_le_bytes());
        eat(&e.toughness.to_le_bytes());
        eat(&[e.types, e.colours]);
    }
    h
}

/// Layer results hash record (`C`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharsRec {
    pub game: u32,
    pub k: u32,
    pub chars_hash: u64,
}

impl CharsRec {
    /// Formats the `C` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(
            out,
            "C\t{}\t{}\t{:016x}",
            self.game, self.k, self.chars_hash
        )
    }
}

/// Verbose layer results bytes record (`F`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharsBytesRec<'a> {
    pub game: u32,
    pub k: u32,
    pub bytes: &'a [u8],
}

impl CharsBytesRec<'_> {
    /// Formats the `F` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(out, "F\t{}\t{}\t", self.game, self.k)?;
        for &b in self.bytes {
            write!(out, "{b:02x}")?;
        }
        Ok(())
    }
}

/// Parses one `C` line (with or without a trailing newline).
pub fn parse_chars(line: &str) -> Result<CharsRec, TraceError> {
    let line = line.strip_suffix('\n').unwrap_or(line);
    let mut it = line.split('\t');
    if it.next() != Some("C") {
        return Err(TraceError::UnknownTag);
    }
    let rec = CharsRec {
        game: parse_u32(next_field(&mut it)?)?,
        k: parse_u32(next_field(&mut it)?)?,
        chars_hash: parse_hex64(next_field(&mut it)?)?,
    };
    ensure_end(&mut it)?;
    Ok(rec)
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: [PermChars; 2] = [
        PermChars {
            obj_ref: 3,
            power: 2,
            toughness: -1,
            types: 0x02,
            colours: 0x04,
        },
        PermChars {
            obj_ref: 0x0102,
            power: 0,
            toughness: 0,
            types: 0x01,
            colours: 0,
        },
    ];

    #[test]
    fn bytes_hash_and_record_agree() {
        let mut b = [0u8; 18];
        assert_eq!(chars_bytes(&E, &mut b), 18);
        assert_eq!(&b[..10], &[2, 0, 3, 0, 2, 0, 0xff, 0xff, 0x02, 0x04]);
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for &x in &b {
            h = (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        assert_eq!(chars_hash(&E), h);
        assert_eq!(chars_bytes(&E, &mut b[..17]), 0);
    }

    #[test]
    fn record_round_trips_and_golden() {
        let mut s = std::string::String::new();
        CharsRec {
            game: 3,
            k: 12,
            chars_hash: chars_hash(&E),
        }
        .write(&mut s)
        .unwrap();
        assert_eq!(parse_chars(&s).unwrap().chars_hash, chars_hash(&E));
        // Shared with the Python reader's test.
        assert_eq!(s, "C\t3\t12\t5b75765a5c1204e2");
        let mut f = std::string::String::new();
        let mut b = [0u8; 18];
        let n = chars_bytes(&E, &mut b);
        CharsBytesRec {
            game: 3,
            k: 12,
            bytes: &b[..n],
        }
        .write(&mut f)
        .unwrap();
        assert_eq!(f, "F\t3\t12\t020003000200ffff02040201000000000100");
        assert_eq!(parse_chars("S\t1\t1\t0"), Err(TraceError::UnknownTag));
        assert_eq!(parse_chars("C\t1\t1"), Err(TraceError::WrongFieldCount));
    }

    #[test]
    fn every_field_moves_the_hash() {
        let base = chars_hash(&E);
        for i in 0..5 {
            let mut e = E;
            match i {
                0 => e[0].obj_ref += 1,
                1 => e[0].power += 1,
                2 => e[0].toughness += 1,
                3 => e[0].types ^= 1,
                _ => e[0].colours ^= 1,
            }
            assert_ne!(chars_hash(&e), base);
        }
    }
}
