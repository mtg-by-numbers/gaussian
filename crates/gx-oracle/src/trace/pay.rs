//! The `M` payment record: how a leader paid, written for a follower to repeat.
//!
//! Included by `trace.rs` (`mod pay`), so this file imports nothing outside
//! `core` and `trace.rs` stays compilable on its own. Design:
//! `xpar-payment-design-1204.md` §4.1; the parity lane is D13.
//!
//! `M\tg\tk\tseat\tpurpose\tn\tsteps\tcost\tpool`
//!
//! * `g` — game ordinal; `seat` — the paying seat.
//! * `k` — the canonical decision count when the payment ends (the `k` the
//!   next `D` record carries, the convention `S` uses).
//! * `purpose` — Grain Rule 10's value for the cast or activation, `0` for a
//!   window outside one (a tax).
//! * `n` — decimal ordinal of this payment within `(g, k)`, from 0.
//! * `steps` — a comma list in activation order, `-` when empty. A mana step
//!   is `RRRR/WUBRGC`: four hex digits of object ref, then six hex digits, one
//!   count per mana type in `W`, `U`, `B`, `R`, `G`, `C` order. A non-mana
//!   part of the payment is `~tap:RRRR`, `~exile:RRRR`, `~sac:RRRR`,
//!   `~life:N` (`N` decimal), or the bare `~unknown` for a part the leader
//!   could not name: a leader counts those (`pay_unknown`) and never drops
//!   one, so a follower sees that the record is incomplete rather than
//!   silently short.
//! * `cost` — the locked cost `GG/WUBRGC` (two hex digits generic, then the six
//!   counts), after the hybrid and Phyrexian announcement.
//! * `pool` — the pool after payment: the comma-separated groups `WUBRGC` for
//!   unrestricted mana and `rWUBRGC` for restricted mana (six hex digits each).
//! * `offer=RRRR:t,…` — optional, and absent from every record written before
//!   it existed: the sorted set of `(ref, mana type)` sources the leader's
//!   window offered at its first pose, `RRRR` four hex digits and `t` one of
//!   `WUBRGC`, or `-` for a window that offered no usable source. XPAY5 reads
//!   it as report-only data (the follower's own set is compared with it and
//!   counted, never made a difference). A record therefore carries 8 or 9
//!   fields after the tag.
//!
//! An `M` record is side data like `O`, `P` and `U`: it never enters a game's
//! rolling digest ([`is_digest_line`](super::is_digest_line) stays `D`, `S`,
//! `E`) and it is written only by a run that names a leader. The Go port
//! (`internal/xcanon/trace.go`, `PayRec`/`AppendPay`/`ParsePay`) emits the same
//! bytes for the same values; the golden literal below is asserted in both
//! test suites.

use core::fmt;

use super::{TraceError, ensure_end, next_field, parse_hex64, parse_u16, parse_u32};

/// The locked cost of the golden record below (shared with the Go test).
#[cfg(test)]
const GOLDEN: &str =
    "M\t3\t12\t2\t3000000000140001\t0\t0114/010000,~life:2\t01/000100\t000000,r000100";

/// One payment a leader made (`M`), read by a follower.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PayRec<'a> {
    pub game: u32,
    pub k: u32,
    pub seat: u8,
    pub purpose: u64,
    pub n: u16,
    pub steps: &'a str,
    pub cost: &'a str,
    pub pool: &'a str,
    /// The `offer` trailer's value: `RRRR:t,…` or `-`, `None` when the record
    /// carries no trailer at all (XPAY5; an additive field).
    pub offer: Option<&'a str>,
}

/// Formats the `M` line (no trailing newline).
pub fn write_pay<W: fmt::Write>(rec: &PayRec<'_>, out: &mut W) -> fmt::Result {
    write!(
        out,
        "M\t{}\t{}\t{}\t{:016x}\t{}\t{}\t{}\t{}",
        rec.game, rec.k, rec.seat, rec.purpose, rec.n, rec.steps, rec.cost, rec.pool
    )?;
    if let Some(offer) = rec.offer {
        write!(out, "\toffer={offer}")?;
    }
    Ok(())
}

/// Parses one `M` line (with or without a trailing `\n` or `\r\n`).
pub fn parse_pay(line: &str) -> Result<PayRec<'_>, TraceError> {
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    let mut it = line.split('\t');
    if it.next() != Some("M") {
        return Err(TraceError::UnknownTag);
    }
    let rec = PayRec {
        game: parse_u32(next_field(&mut it)?)?,
        k: parse_u32(next_field(&mut it)?)?,
        seat: super::parse_u8(next_field(&mut it)?)?,
        purpose: parse_hex64(next_field(&mut it)?)?,
        n: parse_u16(next_field(&mut it)?)?,
        steps: next_field(&mut it)?,
        cost: next_field(&mut it)?,
        pool: next_field(&mut it)?,
        // XPAY5: the optional `offer` trailer. A tenth field that is not one is
        // a wrong field count, so an 8-field record still refuses extra bytes.
        offer: match it.next() {
            None => None,
            Some(field) => match field.strip_prefix("offer=") {
                Some(value) if valid_offer(value) => Some(value),
                Some(_) => return Err(TraceError::InvalidPay),
                None => return Err(TraceError::WrongFieldCount),
            },
        },
    };
    ensure_end(&mut it)?;
    if !valid_steps(rec.steps) || !valid_cost(rec.cost) || !valid_pool(rec.pool) {
        return Err(TraceError::InvalidPay);
    }
    Ok(rec)
}

/// Whether `s` is an `offer` value: `-`, or a comma list of `RRRR:t` with
/// `t` one of `WUBRGC`.
pub fn valid_offer(s: &str) -> bool {
    s == "-"
        || (!s.is_empty()
            && s.split(',').all(|e| match e.split_once(':') {
                Some((obj, ty)) => is_hex(obj, 4) && ty.len() == 1 && "WUBRGC".contains(ty),
                None => false,
            }))
}

fn is_hex(s: &str, digits: usize) -> bool {
    s.len() == digits && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// One mana step `RRRR/WUBRGC`, or one `~tag` non-mana part of a payment.
fn valid_step(step: &str) -> bool {
    if step == "~unknown" {
        return true;
    }
    if let Some(rest) = step.strip_prefix('~') {
        let Some((tag, arg)) = rest.split_once(':') else {
            return false;
        };
        return match tag {
            "tap" | "exile" | "sac" => is_hex(arg, 4),
            "life" => !arg.is_empty() && arg.bytes().all(|b| b.is_ascii_digit()),
            _ => false,
        };
    }
    match step.split_once('/') {
        Some((source, counts)) => is_hex(source, 4) && is_hex(counts, 6),
        None => false,
    }
}

fn valid_steps(steps: &str) -> bool {
    steps == "-" || (!steps.is_empty() && steps.split(',').all(valid_step))
}

fn valid_cost(cost: &str) -> bool {
    match cost.split_once('/') {
        Some((generic, counts)) => is_hex(generic, 2) && is_hex(counts, 6),
        None => false,
    }
}

pub(super) fn valid_pool(pool: &str) -> bool {
    !pool.is_empty()
        && pool.split(',').all(|group| match group.strip_prefix('r') {
            Some(counts) => is_hex(counts, 6),
            None => is_hex(group, 6),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec<'a>(steps: &'a str, cost: &'a str, pool: &'a str) -> PayRec<'a> {
        PayRec {
            game: 3,
            k: 12,
            seat: 2,
            purpose: 0x3000_0000_0014_0001,
            n: 0,
            steps,
            cost,
            pool,
            offer: None,
        }
    }

    #[test]
    fn pay_write_matches_the_shared_golden_line() {
        let mut out = String::new();
        write_pay(
            &rec("0114/010000,~life:2", "01/000100", "000000,r000100"),
            &mut out,
        )
        .unwrap();
        assert_eq!(out, GOLDEN);
        let parsed = parse_pay(GOLDEN).expect("parse the golden line");
        assert_eq!(
            parsed,
            rec("0114/010000,~life:2", "01/000100", "000000,r000100")
        );
        let mut again = String::new();
        write_pay(&parsed, &mut again).unwrap();
        assert_eq!(again, GOLDEN);
    }

    #[test]
    fn pay_round_trips_empty_steps_and_life() {
        for (steps, cost, pool) in [
            ("-", "00/000000", "000000"),
            ("~life:2", "02/000000", "000000"),
            ("~unknown", "01/000000", "000000"),
            (
                "~tap:0114,~sac:0200,~exile:0300",
                "ff/012345",
                "000000,r000110",
            ),
        ] {
            let mut out = String::new();
            write_pay(&rec(steps, cost, pool), &mut out).unwrap();
            assert!(out.starts_with("M\t3\t12\t2\t3000000000140001\t0\t"));
            assert_eq!(parse_pay(&out).unwrap(), rec(steps, cost, pool));
            assert_eq!(
                parse_pay(&format!("{out}\r\n")).unwrap(),
                rec(steps, cost, pool)
            );
        }
    }

    #[test]
    fn pay_offer_trailer_is_optional_and_round_trips() {
        // XPAY5: the additive tenth field. A record without it parses and
        // writes byte-for-byte as before; one with it keeps the set.
        let plain = parse_pay(GOLDEN).expect("the golden line parses");
        assert_eq!(plain.offer, None, "an 8-field record has no offer set");
        let with = format!("{GOLDEN}\toffer=0114:U,0119:R");
        let rec = parse_pay(&with).expect("a 10-field record parses");
        assert_eq!(rec.offer, Some("0114:U,0119:R"));
        let mut out = String::new();
        write_pay(&rec, &mut out).unwrap();
        assert_eq!(out, with);
        let empty = format!("{GOLDEN}\toffer=-");
        let none = parse_pay(&empty).expect("an empty set parses");
        assert_eq!(none.offer, Some("-"));
        for bad in [
            "0114:u", "0114:X", "114:U", "0114/U", "0114:UU", "0114:U,", "",
        ] {
            assert!(!valid_offer(bad), "{bad}");
            assert_eq!(
                parse_pay(&format!("{GOLDEN}\toffer={bad}")),
                Err(TraceError::InvalidPay),
                "{bad}"
            );
        }
    }

    #[test]
    fn m_record_is_never_a_digest_line() {
        assert!(!super::super::is_digest_line(GOLDEN));
        assert!(super::super::is_digest_line(
            "D\t3\t12\t2\t1\t0000000000000000\t0\t0000000000000000\t0\t0000000000000000"
        ));
        assert!(super::super::is_digest_line("S\t3\t12\t0000000000000000"));
        assert!(super::super::is_digest_line("E\t3\t0\t5\t2\t2\t0"));
    }

    #[test]
    fn malformed_pay_lines_are_refused() {
        let bad = [
            (GOLDEN.replace("M\t3", "N\t3"), TraceError::UnknownTag),
            (
                GOLDEN.replace("3000000000140001", "30000000001400G1"),
                TraceError::InvalidHex,
            ),
            (
                GOLDEN.replace("0114/010000", "0114/01000"),
                TraceError::InvalidPay,
            ),
            (GOLDEN.replace("~life:2", "~life:x"), TraceError::InvalidPay),
            (GOLDEN.replace("~life:2", "~burn:2"), TraceError::InvalidPay),
            (
                GOLDEN.replace("~life:2", "~unknown:0"),
                TraceError::InvalidPay,
            ),
            (
                GOLDEN.replace("01/000100", "1/000100"),
                TraceError::InvalidPay,
            ),
            (
                GOLDEN.replace("000000,r000100", "000000,r00100"),
                TraceError::InvalidPay,
            ),
        ];
        for (line, want) in bad {
            assert_eq!(parse_pay(&line), Err(want), "{line}");
        }
        assert_eq!(parse_pay(""), Err(TraceError::UnknownTag));
        assert_eq!(
            parse_pay(&format!("{GOLDEN}\textra")),
            Err(TraceError::WrongFieldCount)
        );
    }
}
