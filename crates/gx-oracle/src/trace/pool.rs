//! The `Y` pool record: each seat's mana pool at one sync point.
//!
//! Included by `trace.rs` (`mod pool`), so this file imports nothing outside
//! `core` and `trace.rs` stays compilable on its own. Design: issue 6039.
//!
//! `Y\tg\tk\tpool0\tpool1\t…`
//!
//! * `g`, `k` — the game ordinal and the canonical decision count, as `S`
//!   carries them.
//! * one `pool` field per seat in seat order, each in the encoding of the `M`
//!   record's `pool` column: the comma-separated groups `WUBRGC` for
//!   unrestricted mana and `rWUBRGC` for restricted mana, six hex digits each.
//!
//! A `Y` record is verbose side data like `O` and `P`: it never enters a
//! game's rolling digest ([`is_digest_line`](super::is_digest_line) stays `D`,
//! `S`, `E`), and a comparison reads it only to name a field at a divergence.

use core::fmt;

use super::{TraceError, next_field, parse_u32};

/// The pools of every seat at one sync point (`Y`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolRec<'a> {
    pub game: u32,
    pub k: u32,
    /// The seats' pool fields joined by tabs, in seat order (at least one).
    pub pools: &'a str,
}

impl<'a> PoolRec<'a> {
    /// The pool field of `seat`, `None` past the last seat.
    pub fn seat(&self, seat: usize) -> Option<&'a str> {
        self.pools.split('\t').nth(seat)
    }

    /// Formats the `Y` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(out, "Y\t{}\t{}\t{}", self.game, self.k, self.pools)
    }
}

/// Parses one `Y` line (with or without a trailing `\n` or `\r\n`).
pub fn parse_pool(line: &str) -> Result<PoolRec<'_>, TraceError> {
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    let mut it = line.split('\t');
    if it.next() != Some("Y") {
        return Err(TraceError::UnknownTag);
    }
    let game = parse_u32(next_field(&mut it)?)?;
    let k = parse_u32(next_field(&mut it)?)?;
    next_field(&mut it)?;
    let pools = line
        .splitn(4, '\t')
        .nth(3)
        .ok_or(TraceError::WrongFieldCount)?;
    if !pools.split('\t').all(super::pay::valid_pool) {
        return Err(TraceError::InvalidPay);
    }
    Ok(PoolRec { game, k, pools })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOLDEN: &str = "Y\t3\t12\t000000\t010000,r000100";

    #[test]
    fn pool_round_trips_the_golden_line() {
        let rec = parse_pool(GOLDEN).expect("parse");
        assert_eq!(rec.game, 3);
        assert_eq!(rec.k, 12);
        assert_eq!(rec.seat(0), Some("000000"));
        assert_eq!(rec.seat(1), Some("010000,r000100"));
        assert_eq!(rec.seat(2), None);
        let mut out = String::new();
        rec.write(&mut out).unwrap();
        assert_eq!(out, GOLDEN);
        assert_eq!(parse_pool(&format!("{GOLDEN}\r\n")).unwrap(), rec);
        assert_eq!(
            super::super::parse_line(GOLDEN),
            Ok(super::super::Record::Pool(rec))
        );
    }

    #[test]
    fn pool_refuses_malformed_lines() {
        assert_eq!(parse_pool("M\t3\t12\t000000"), Err(TraceError::UnknownTag));
        assert_eq!(parse_pool("Y\t3\t12"), Err(TraceError::WrongFieldCount));
        assert_eq!(parse_pool("Y\t3\t12\t00000"), Err(TraceError::InvalidPay));
        assert_eq!(
            super::super::parse_line("Y\t3\t12\t00000"),
            Err(TraceError::InvalidPay)
        );
        assert_eq!(
            parse_pool("Y\t3\t12\t000000\tzz0000"),
            Err(TraceError::InvalidPay)
        );
    }

    #[test]
    fn pool_is_not_a_digest_line() {
        assert!(!super::super::is_digest_line(GOLDEN));
    }
}
