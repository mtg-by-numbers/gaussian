//! The `L` hidden-zone record: each seat's hand and library refs at one sync point.
//!
//! Included by `trace.rs` (`mod zones`), so this file imports nothing outside
//! `core` and `trace.rs` stays compilable on its own. Design: issue 6122.
//!
//! `L\tg\tk\tseat0\tseat1\t…`
//!
//! * `g`, `k` — the game ordinal and the canonical decision count, as `S`
//!   carries them.
//! * one field per seat in seat order, `hand;library`: each side is a
//!   comma-separated list of refs in lowercase hex (no padding). The hand is
//!   sorted ascending; the library is in order, top card first. An empty zone
//!   is an empty side (`;` alone is an empty hand and an empty library).
//!
//! An `L` record is verbose side data like `Y`: it never enters a game's
//! rolling digest, and a comparison reads it only to name what differs at a
//! divergence.

use core::fmt;

use super::{TraceError, next_field, parse_u32};

/// The hand and library refs of every seat at one sync point (`L`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZonesRec<'a> {
    pub game: u32,
    pub k: u32,
    /// The seats' `hand;library` fields joined by tabs, in seat order (at least one).
    pub zones: &'a str,
}

impl<'a> ZonesRec<'a> {
    /// The `(hand, library)` lists of `seat`, `None` past the last seat.
    pub fn seat(&self, seat: usize) -> Option<(&'a str, &'a str)> {
        self.zones.split('\t').nth(seat)?.split_once(';')
    }

    /// Formats the `L` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(out, "L\t{}\t{}\t{}", self.game, self.k, self.zones)
    }
}

fn valid_refs(list: &str) -> bool {
    list.is_empty()
        || list.split(',').all(|r| {
            (1..=4).contains(&r.len()) && r.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// Parses one `L` line (with or without a trailing `\n` or `\r\n`).
pub fn parse_zones(line: &str) -> Result<ZonesRec<'_>, TraceError> {
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    let mut it = line.split('\t');
    if it.next() != Some("L") {
        return Err(TraceError::UnknownTag);
    }
    let game = parse_u32(next_field(&mut it)?)?;
    let k = parse_u32(next_field(&mut it)?)?;
    next_field(&mut it)?;
    let zones = line
        .splitn(4, '\t')
        .nth(3)
        .ok_or(TraceError::WrongFieldCount)?;
    let ok = zones.split('\t').all(|f| {
        f.split_once(';')
            .is_some_and(|(h, l)| valid_refs(h) && valid_refs(l))
    });
    if !ok {
        return Err(TraceError::InvalidHex);
    }
    Ok(ZonesRec { game, k, zones })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: &str = "L\t3\t12\t1,2,5;a,4001\t;";

    #[test]
    fn zones_round_trips_the_golden_line() {
        let rec = parse_zones(GOLDEN).expect("parse");
        assert_eq!((rec.game, rec.k), (3, 12));
        assert_eq!(rec.seat(0), Some(("1,2,5", "a,4001")));
        assert_eq!(rec.seat(1), Some(("", "")));
        assert_eq!(rec.seat(2), None);
        let mut out = String::new();
        rec.write(&mut out).unwrap();
        assert_eq!(out, GOLDEN);
        assert_eq!(parse_zones(&format!("{GOLDEN}\r\n")).unwrap(), rec);
        assert_eq!(
            super::super::parse_line(GOLDEN),
            Ok(super::super::Record::Zones(rec))
        );
    }

    #[test]
    fn zones_refuses_malformed_lines() {
        assert_eq!(parse_zones("Y\t3\t12\t;"), Err(TraceError::UnknownTag));
        assert_eq!(parse_zones("L\t3\t12"), Err(TraceError::WrongFieldCount));
        assert_eq!(parse_zones("L\t3\t12\t1,2"), Err(TraceError::InvalidHex));
        assert_eq!(parse_zones("L\t3\t12\tg;"), Err(TraceError::InvalidHex));
        assert_eq!(parse_zones("L\t3\t12\t1,,2;"), Err(TraceError::InvalidHex));
        assert_eq!(parse_zones("L\t3\t12\t12345;"), Err(TraceError::InvalidHex));
    }
}
