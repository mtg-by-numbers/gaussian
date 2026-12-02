//! TSV formatter and parser for trace v2 observability records (`A V Q K W R H T`).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); extends
//! `gx_oracle::trace` (`trace=2`). None of these records ever enter a parity
//! trace's rolling digest (`D`, `S`, and `E` lines only).
//!
//! # Line grammar (tab separated, no trailing newline)
//!
//! Hashes, search seeds, and canonical actions are 16 lowercase hex digits;
//! booleans are `0` or `1`; all other numbers are decimal.
//!
//! | Tag | Format |
//! |---|---|
//! | `A` | `A\tg\tk\tpolicy\tdigest\tnative\tlevel\texact` |
//! | `V` | `V\tg\tk\tevals\tbatch\ttop1\ttop2[\tv0\t...\tv(seats-1)]` |
//! | `Q` | `Q\tg\tk\tbudget\tdone\tnodes\tdepth\trollout\tevals\tbatches\ttruncated\tstop\tseed` |
//! | `K` | `K\tg\tk\trank\toption\taction\tvisits\tmean\tprior` |
//! | `W` | `W\tg\tk\tcells\tmacs\tcalls` |
//! | `R` | `R\tg\tk\tsim\ta,a,...` |
//! | `H` | `H\tg\tk\tpolicy\tchosen\tvalue\tagree` |
//! | `T` | `T\tg\tk\tnanos` (driver-only; excluded from every hash) |

use core::fmt;

use super::records::{
    ChildRec, DecisionRec, EvalRec, MAX_ROLLOUT_ANSWERS, MAX_VALUE_SEATS, RolloutRec, SearchRec,
    ShadowRec, TimingRec, WorkRec,
};

/// Borrowed view of a parsed `A` line (policy name borrows from the input line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedDecision<'a> {
    pub g: u32,
    pub k: u32,
    pub policy: &'a str,
    pub digest: u64,
    pub native: u16,
    pub level: u8,
    pub exact: bool,
}

impl ParsedDecision<'static> {
    /// Projects a [`DecisionRec`] to the exact fields carried on an `A` line.
    pub const fn from_rec(r: &DecisionRec) -> Self {
        Self {
            g: r.g,
            k: r.k,
            policy: r.policy,
            digest: r.digest,
            native: r.native,
            level: r.level,
            exact: r.exact,
        }
    }
}

/// Borrowed view of a parsed `H` line (shadow policy name borrows from the input line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedShadow<'a> {
    pub g: u32,
    pub k: u32,
    pub policy: &'a str,
    pub chosen: u16,
    pub value: i32,
    pub agree: bool,
}

impl ParsedShadow<'static> {
    /// Projects a [`ShadowRec`] to the exact fields carried on an `H` line.
    pub const fn from_rec(r: &ShadowRec) -> Self {
        Self {
            g: r.g,
            k: r.k,
            policy: r.policy,
            chosen: r.chosen,
            value: r.value,
            agree: r.agree,
        }
    }
}

/// One parsed trace v2 observability line (zero allocations).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    Decision(ParsedDecision<'a>),
    Eval(EvalRec),
    Search(SearchRec),
    Child(ChildRec),
    Work(WorkRec),
    Rollout(RolloutRec),
    Shadow(ParsedShadow<'a>),
    Timing(TimingRec),
}

/// Error returned by [`parse_line`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    EmptyLine,
    UnknownTag,
    WrongFieldCount,
    InvalidInt,
    InvalidBool,
    InvalidHex,
    TooManyValues,
    TooManyAnswers,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::EmptyLine => "empty observability line",
            Self::UnknownTag => "unknown observability record tag",
            Self::WrongFieldCount => "wrong number of TSV fields",
            Self::InvalidInt => "invalid integer field",
            Self::InvalidBool => "invalid boolean field (expected 0 or 1)",
            Self::InvalidHex => "invalid 16-digit lowercase hex field",
            Self::TooManyValues => "too many value entries (max 8)",
            Self::TooManyAnswers => "too many rollout answers (max 64)",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for ParseError {}

/// Formats an `A` record (no trailing newline).
pub fn write_decision<W: fmt::Write>(out: &mut W, r: &DecisionRec) -> fmt::Result {
    write!(
        out,
        "A\t{}\t{}\t{}\t{:016x}\t{}\t{}\t{}",
        r.g,
        r.k,
        r.policy,
        r.digest,
        r.native,
        r.level,
        u8::from(r.exact)
    )
}

/// Formats a `V` record (no trailing newline).
pub fn write_eval<W: fmt::Write>(out: &mut W, r: &EvalRec) -> fmt::Result {
    write!(
        out,
        "V\t{}\t{}\t{}\t{}\t{}\t{}",
        r.g, r.k, r.evals, r.batch, r.top[0], r.top[1]
    )?;
    for &v in r.values() {
        write!(out, "\t{v}")?;
    }
    Ok(())
}

/// Formats a `Q` record (no trailing newline).
pub fn write_search<W: fmt::Write>(out: &mut W, r: &SearchRec) -> fmt::Result {
    write!(
        out,
        "Q\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:016x}",
        r.g,
        r.k,
        r.budget_sims,
        r.sims_done,
        r.nodes,
        r.max_depth,
        r.rollout_decisions,
        r.evals,
        r.batches,
        u8::from(r.truncated),
        r.stop,
        r.seed
    )
}

/// Formats a `K` record (no trailing newline).
pub fn write_child<W: fmt::Write>(out: &mut W, r: &ChildRec) -> fmt::Result {
    write!(
        out,
        "K\t{}\t{}\t{}\t{}\t{:016x}\t{}\t{}\t{}",
        r.g, r.k, r.rank, r.option, r.action, r.visits, r.mean_q16, r.prior_q16
    )
}

/// Formats a `W` record (no trailing newline).
pub fn write_work<W: fmt::Write>(out: &mut W, r: &WorkRec) -> fmt::Result {
    write!(
        out,
        "W\t{}\t{}\t{}\t{}\t{}",
        r.g, r.k, r.cells, r.macs, r.kernel_calls
    )
}

/// Formats an `R` record (no trailing newline).
pub fn write_rollout<W: fmt::Write>(out: &mut W, r: &RolloutRec) -> fmt::Result {
    write!(out, "R\t{}\t{}\t{}\t", r.g, r.k, r.sim)?;
    for (i, &a) in r.answers_slice().iter().enumerate() {
        if i > 0 {
            out.write_char(',')?;
        }
        write!(out, "{a}")?;
    }
    Ok(())
}

/// Formats an `H` record (no trailing newline).
pub fn write_shadow<W: fmt::Write>(out: &mut W, r: &ShadowRec) -> fmt::Result {
    write!(
        out,
        "H\t{}\t{}\t{}\t{}\t{}\t{}",
        r.g,
        r.k,
        r.policy,
        r.chosen,
        r.value,
        u8::from(r.agree)
    )
}

/// Formats a driver-only `T` timing record (no trailing newline).
///
/// Timing lines are excluded from every digest and rolling hash.
pub fn write_timing<W: fmt::Write>(out: &mut W, r: &TimingRec) -> fmt::Result {
    write!(out, "T\t{}\t{}\t{}", r.g, r.k, r.nanos)
}

/// Parses one trace v2 observability line (with or without a trailing `\n` or
/// `\r\n`). Allocates nothing.
pub fn parse_line(line: &str) -> Result<Line<'_>, ParseError> {
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.is_empty() {
        return Err(ParseError::EmptyLine);
    }
    let mut it = line.split('\t');
    let tag = it.next().ok_or(ParseError::EmptyLine)?;
    match tag {
        "A" => parse_decision(&mut it).map(Line::Decision),
        "V" => parse_eval(&mut it).map(Line::Eval),
        "Q" => parse_search(&mut it).map(Line::Search),
        "K" => parse_child(&mut it).map(Line::Child),
        "W" => parse_work(&mut it).map(Line::Work),
        "R" => parse_rollout(&mut it).map(Line::Rollout),
        "H" => parse_shadow(&mut it).map(Line::Shadow),
        "T" => parse_timing(&mut it).map(Line::Timing),
        _ => Err(ParseError::UnknownTag),
    }
}

fn next<'a>(it: &mut core::str::Split<'a, char>) -> Result<&'a str, ParseError> {
    it.next().ok_or(ParseError::WrongFieldCount)
}

fn end(it: &mut core::str::Split<'_, char>) -> Result<(), ParseError> {
    if it.next().is_some() {
        Err(ParseError::WrongFieldCount)
    } else {
        Ok(())
    }
}

fn parse_decision<'a>(
    it: &mut core::str::Split<'a, char>,
) -> Result<ParsedDecision<'a>, ParseError> {
    let rec = ParsedDecision {
        g: parse_u32(next(it)?)?,
        k: parse_u32(next(it)?)?,
        policy: next(it)?,
        digest: parse_hex64(next(it)?)?,
        native: parse_u16(next(it)?)?,
        level: parse_u8(next(it)?)?,
        exact: parse_bool(next(it)?)?,
    };
    end(it)?;
    Ok(rec)
}

fn parse_eval(it: &mut core::str::Split<'_, char>) -> Result<EvalRec, ParseError> {
    let g = parse_u32(next(it)?)?;
    let k = parse_u32(next(it)?)?;
    let evals = parse_u16(next(it)?)?;
    let batch = parse_u16(next(it)?)?;
    let top0 = parse_i32(next(it)?)?;
    let top1 = parse_i32(next(it)?)?;
    let mut value = [0i32; MAX_VALUE_SEATS];
    let mut seats = 0usize;
    for tok in it {
        if seats >= MAX_VALUE_SEATS {
            return Err(ParseError::TooManyValues);
        }
        value[seats] = parse_i32(tok)?;
        seats += 1;
    }
    Ok(EvalRec {
        g,
        k,
        evals,
        batch,
        top: [top0, top1],
        value,
        seats: seats as u8,
    })
}

fn parse_search(it: &mut core::str::Split<'_, char>) -> Result<SearchRec, ParseError> {
    let rec = SearchRec {
        g: parse_u32(next(it)?)?,
        k: parse_u32(next(it)?)?,
        budget_sims: parse_u32(next(it)?)?,
        sims_done: parse_u32(next(it)?)?,
        nodes: parse_u32(next(it)?)?,
        max_depth: parse_u16(next(it)?)?,
        rollout_decisions: parse_u32(next(it)?)?,
        evals: parse_u32(next(it)?)?,
        batches: parse_u32(next(it)?)?,
        truncated: parse_bool(next(it)?)?,
        stop: parse_u8(next(it)?)?,
        seed: parse_hex64(next(it)?)?,
    };
    end(it)?;
    Ok(rec)
}

fn parse_child(it: &mut core::str::Split<'_, char>) -> Result<ChildRec, ParseError> {
    let rec = ChildRec {
        g: parse_u32(next(it)?)?,
        k: parse_u32(next(it)?)?,
        rank: parse_u16(next(it)?)?,
        option: parse_u16(next(it)?)?,
        action: parse_hex64(next(it)?)?,
        visits: parse_u32(next(it)?)?,
        mean_q16: parse_i32(next(it)?)?,
        prior_q16: parse_i32(next(it)?)?,
    };
    end(it)?;
    Ok(rec)
}

fn parse_work(it: &mut core::str::Split<'_, char>) -> Result<WorkRec, ParseError> {
    let rec = WorkRec {
        g: parse_u32(next(it)?)?,
        k: parse_u32(next(it)?)?,
        cells: parse_u64(next(it)?)?,
        macs: parse_u64(next(it)?)?,
        kernel_calls: parse_u64(next(it)?)?,
    };
    end(it)?;
    Ok(rec)
}

fn parse_rollout(it: &mut core::str::Split<'_, char>) -> Result<RolloutRec, ParseError> {
    let g = parse_u32(next(it)?)?;
    let k = parse_u32(next(it)?)?;
    let sim = parse_u32(next(it)?)?;
    let raw = next(it)?;
    end(it)?;
    let mut answers = [0u16; MAX_ROLLOUT_ANSWERS];
    let mut len = 0usize;
    if !raw.is_empty() {
        for tok in raw.split(',') {
            if len >= MAX_ROLLOUT_ANSWERS {
                return Err(ParseError::TooManyAnswers);
            }
            answers[len] = parse_u16(tok)?;
            len += 1;
        }
    }
    Ok(RolloutRec {
        g,
        k,
        sim,
        len: len as u8,
        answers,
    })
}

fn parse_shadow<'a>(it: &mut core::str::Split<'a, char>) -> Result<ParsedShadow<'a>, ParseError> {
    let rec = ParsedShadow {
        g: parse_u32(next(it)?)?,
        k: parse_u32(next(it)?)?,
        policy: next(it)?,
        chosen: parse_u16(next(it)?)?,
        value: parse_i32(next(it)?)?,
        agree: parse_bool(next(it)?)?,
    };
    end(it)?;
    Ok(rec)
}

fn parse_timing(it: &mut core::str::Split<'_, char>) -> Result<TimingRec, ParseError> {
    let rec = TimingRec {
        g: parse_u32(next(it)?)?,
        k: parse_u32(next(it)?)?,
        nanos: parse_u64(next(it)?)?,
    };
    end(it)?;
    Ok(rec)
}

fn parse_bool(s: &str) -> Result<bool, ParseError> {
    match s {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(ParseError::InvalidBool),
    }
}

fn parse_hex64(s: &str) -> Result<u64, ParseError> {
    let b = s.as_bytes();
    if b.len() != 16 {
        return Err(ParseError::InvalidHex);
    }
    let mut v = 0u64;
    for &c in b {
        let nib = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => return Err(ParseError::InvalidHex),
        };
        v = (v << 4) | u64::from(nib);
    }
    Ok(v)
}

fn parse_u8(s: &str) -> Result<u8, ParseError> {
    s.parse().map_err(|_| ParseError::InvalidInt)
}

fn parse_u16(s: &str) -> Result<u16, ParseError> {
    s.parse().map_err(|_| ParseError::InvalidInt)
}

fn parse_u32(s: &str) -> Result<u32, ParseError> {
    s.parse().map_err(|_| ParseError::InvalidInt)
}

fn parse_u64(s: &str) -> Result<u64, ParseError> {
    s.parse().map_err(|_| ParseError::InvalidInt)
}

fn parse_i32(s: &str) -> Result<i32, ParseError> {
    s.parse().map_err(|_| ParseError::InvalidInt)
}
