//! `gx-oracle::trace`: TSV parity trace formatter and parser.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! This file imports nothing outside `core` (with optional `std` helpers
//! gated behind `#[cfg(feature = "std")]`) so standalone adapters can compile
//! it directly (`rustc --edition 2024 --crate-type lib trace.rs`).
//!
//! # Record format (TSV, one record per line)
//!
//! Hashes and canonical actions are always 16 lowercase hex digits.
//!
//! | Tag | Fields |
//! |---|---|
//! | `#` | `# engine=<e> commit=<c> policy=<p> view=<masked\|clairvoyant> start=<sha256> seats=<N> trace=<V> [pay=lead\|follow]` |
//! | `D` | `D\tg\tk\tseat\tkind\tpurpose\tn\toptions-hash\tchosen\taction` |
//! | `S` | `S\tg\tk\tprojection-hash` |
//! | `E` | `E\tg\twinner\tturns\tcanonical-decisions\tnative-decisions\telided` |
//! | `X` | `X\tg\tk\tclass\tdetail` (`class` is `chance`, `stall`, `unencodable`, `error`, or `follow`) |
//! | `M` | `M\tg\tk\tseat\tpurpose\tn\tsteps\tcost\tpool[\toffer=…]` (side data: the payment a leader made, [`PayRec`]) |
//! | `C` | `C\tg\tk\tchars-hash` (side data: each permanent's layer results, [`CharsRec`]; verbose extra `F\tg\tk\tbytes-hex`) |
//! | `O` | `O\tg\tk\taction,action,...` (verbose extra: sorted options) |
//! | `P` | `P\tg\tk\tprojection-bytes-hex` (verbose extra: raw projection bytes) |
//! | `Y` | `Y\tg\tk\tpool0\tpool1…` (verbose side data: each seat's mana pool, the `M` record's `pool` encoding, [`PoolRec`]) |
//! | `L` | `L\tg\tk\tseat0\tseat1…` (verbose side data: each seat's `hand;library` refs, hand sorted, library top first, [`ZonesRec`]) |
//! | `B` | `B\tg\tk\tview-hash` (bot view hash, before the `D` it informed) |
//! | `U` | `U\tg\tk\tview-bytes-hex` (verbose extra: raw bot view bytes) |
//!
//! [`Header::write`] emits `trace=2`; parsing a v1 header without `trace=`
//! yields `trace: 1`.
//!
//! Perf-mode rolling digests hash every `D`, `S`, and `E` line of a game
//! (see `canon::rolling`). `rolling` stays over `D`, `S`, and `E` only:
//! headers (`#`), exceptions (`X`), bot view records (`B`, `U`), verbose extras (`O`, `P`),
//! payment scripts (`M`), pools (`Y`), hidden zones (`L`), layer results (`C`, `F`), and trace v2
//! observability records (`A`, `V`, `Q`, `K`, `W`, `R`, `H`, `T`, defined by
//! `gx_policy::obs`) never enter it. Parity runs always use `view=masked`.
//!
//! # Payment scripts
//!
//! A comparison run may name one engine the leader of each payment window: it
//! writes what it did as an `M` record and the other engine, the follower,
//! must pay the same way or stop with `X ... follow`. The `M` layout, its
//! writer and its reader are in `trace/pay.rs`; the header's optional
//! `pay=lead|follow` key says which role the trace was written under.

#![forbid(unsafe_code)]

use core::fmt;

/// View mode recorded in a trace header (`view=masked` or `view=clairvoyant`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    /// Masked seat view (the default, and required for parity runs).
    #[default]
    Masked,
    /// Full-information view (analysis only; refused at live tables).
    Clairvoyant,
}

impl ViewMode {
    /// Wire string emitted in the trace header.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Masked => "masked",
            Self::Clairvoyant => "clairvoyant",
        }
    }

    /// Parses `"masked"` or `"clairvoyant"`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "masked" => Some(Self::Masked),
            "clairvoyant" => Some(Self::Clairvoyant),
            _ => None,
        }
    }
}

/// Payment role recorded in a trace header (`pay=lead` or `pay=follow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayRole {
    /// This engine paid its own way and wrote the `M` records.
    Lead,
    /// This engine paid the leader's `M` records or stopped with `X ... follow`.
    Follow,
}

impl PayRole {
    /// Wire string emitted in the trace header.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lead => "lead",
            Self::Follow => "follow",
        }
    }

    /// Parses `"lead"` or `"follow"`.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "lead" => Some(Self::Lead),
            "follow" => Some(Self::Follow),
            _ => None,
        }
    }
}

/// Current trace format version written by [`Header::write`] (`trace=2`).
pub const TRACE_VERSION: u8 = 2;

/// Trace header line (`# engine=... commit=... policy=... view=... start=... seats=N trace=2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header<'a> {
    pub engine: &'a str,
    pub commit: &'a str,
    pub policy: &'a str,
    pub view: ViewMode,
    pub start: &'a str,
    pub seats: u8,
    /// Trace format version (`trace=N`). Absent in v1 headers, which parse as
    /// `1`; [`Header::write`] writes `trace=2` by default.
    pub trace: u8,
    /// Payment role (`pay=lead|follow`), written only when set.
    pub pay: Option<PayRole>,
}

impl Default for Header<'_> {
    fn default() -> Self {
        Self {
            engine: "",
            commit: "",
            policy: "",
            view: ViewMode::Masked,
            start: "",
            seats: 0,
            trace: TRACE_VERSION,
            pay: None,
        }
    }
}

/// Canonical decision record (`D`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecisionRec {
    pub game: u32,
    pub k: u32,
    pub seat: u8,
    pub kind: u8,
    pub purpose: u64,
    pub n: u16,
    pub options_hash: u64,
    pub chosen: u16,
    pub action: u64,
}

/// Sync-point projection hash record (`S`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncRec {
    pub game: u32,
    pub k: u32,
    pub projection_hash: u64,
}

/// Game-end summary record (`E`). `winner` is `-1` for a draw/no winner, or `0..7`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndRec {
    pub game: u32,
    pub winner: i8,
    pub turns: u32,
    pub canonical_decisions: u32,
    pub native_decisions: u32,
    pub elided: u32,
}

/// Exception record class (`X`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExceptionClass {
    Chance,
    Stall,
    Unencodable,
    Error,
    /// A follower could not take the leader's payment step
    /// (`follow not-offered RRRR` and the other details in `trace/pay.rs`).
    Follow,
}

impl ExceptionClass {
    /// Wire string emitted in an `X` record.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chance => "chance",
            Self::Stall => "stall",
            Self::Unencodable => "unencodable",
            Self::Error => "error",
            Self::Follow => "follow",
        }
    }

    /// Parses an exception class token.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "chance" => Some(Self::Chance),
            "stall" => Some(Self::Stall),
            "unencodable" => Some(Self::Unencodable),
            "error" => Some(Self::Error),
            "follow" => Some(Self::Follow),
            _ => None,
        }
    }
}

/// Exception record (`X`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExceptionRec<'a> {
    pub game: u32,
    pub k: u32,
    pub class: ExceptionClass,
    pub detail: &'a str,
}

/// Verbose options record (`O`) for formatting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptionsRec<'a> {
    pub game: u32,
    pub k: u32,
    pub options: &'a [u64],
}

/// Verbose projection-bytes record (`P`) for formatting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectionBytesRec<'a> {
    pub game: u32,
    pub k: u32,
    pub bytes: &'a [u8],
}

/// Bot view hash record (`B`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BotViewRec {
    pub game: u32,
    pub k: u32,
    pub view_hash: u64,
}

/// Verbose bot view bytes record (`U`) for formatting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewBytesRec<'a> {
    pub game: u32,
    pub k: u32,
    pub bytes: &'a [u8],
}

/// Any parsed trace line (zero-allocation; `O` and `P` carry raw slices to
/// decode into caller buffers via [`parse_options_into`] / [`parse_hex_bytes_into`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record<'a> {
    Header(Header<'a>),
    Decision(DecisionRec),
    Sync(SyncRec),
    End(EndRec),
    Exception(ExceptionRec<'a>),
    OptionsRaw { game: u32, k: u32, raw: &'a str },
    ProjectionRaw { game: u32, k: u32, raw: &'a str },
    Pool(PoolRec<'a>),
    Zones(ZonesRec<'a>),
    BotView(BotViewRec),
    ViewRaw { game: u32, k: u32, raw: &'a str },
}

/// Error returned when parsing a trace line or payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceError {
    EmptyLine,
    UnknownTag,
    WrongFieldCount,
    InvalidInt,
    InvalidHex,
    InvalidHeader,
    InvalidViewMode,
    InvalidExceptionClass,
    InvalidPay,
    BufferTooSmall,
}

impl fmt::Display for TraceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            Self::EmptyLine => "empty trace line",
            Self::UnknownTag => "unknown record tag",
            Self::WrongFieldCount => "wrong number of TSV fields",
            Self::InvalidInt => "invalid integer field",
            Self::InvalidHex => "invalid lowercase hex field",
            Self::InvalidHeader => "invalid trace header",
            Self::InvalidViewMode => "invalid view mode",
            Self::InvalidExceptionClass => "invalid exception class",
            Self::InvalidPay => "invalid payment record",
            Self::BufferTooSmall => "caller buffer too small",
        };
        f.write_str(msg)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for TraceError {}

/// Returns `true` if `line` is a `D`, `S`, or `E` record that enters a game's
/// perf-mode rolling digest.
///
/// `rolling` stays over `D`, `S`, and `E` only: `M` payment scripts and the
/// `A`, `V`, `Q`, `K`, `W`, `R`, `H`, and `T` observability records never
/// enter it.
pub fn is_digest_line(line: &str) -> bool {
    let b = line.as_bytes();
    b.len() >= 2 && b[1] == b'\t' && matches!(b[0], b'D' | b'S' | b'E')
}

impl Header<'_> {
    /// Formats the header line (no trailing newline), writing `trace=2` (or
    /// `self.trace` when non-zero).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        let trace = if self.trace == 0 {
            TRACE_VERSION
        } else {
            self.trace
        };
        write!(
            out,
            "# engine={} commit={} policy={} view={} start={} seats={} trace={}",
            self.engine,
            self.commit,
            self.policy,
            self.view.as_str(),
            self.start,
            self.seats,
            trace
        )?;
        if let Some(pay) = self.pay {
            write!(out, " pay={}", pay.as_str())?;
        }
        Ok(())
    }
}

impl DecisionRec {
    /// Formats the `D` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(
            out,
            "D\t{}\t{}\t{}\t{}\t{:016x}\t{}\t{:016x}\t{}\t{:016x}",
            self.game,
            self.k,
            self.seat,
            self.kind,
            self.purpose,
            self.n,
            self.options_hash,
            self.chosen,
            self.action
        )
    }
}

impl SyncRec {
    /// Formats the `S` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(
            out,
            "S\t{}\t{}\t{:016x}",
            self.game, self.k, self.projection_hash
        )
    }
}

impl BotViewRec {
    /// Formats the `B` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(out, "B\t{}\t{}\t{:016x}", self.game, self.k, self.view_hash)
    }
}

impl ViewBytesRec<'_> {
    /// Formats the `U` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(out, "U\t{}\t{}\t", self.game, self.k)?;
        for &b in self.bytes {
            write!(out, "{b:02x}")?;
        }
        Ok(())
    }
}

impl EndRec {
    /// Formats the `E` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(
            out,
            "E\t{}\t{}\t{}\t{}\t{}\t{}",
            self.game,
            self.winner,
            self.turns,
            self.canonical_decisions,
            self.native_decisions,
            self.elided
        )
    }
}

impl ExceptionRec<'_> {
    /// Formats the `X` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(
            out,
            "X\t{}\t{}\t{}\t{}",
            self.game,
            self.k,
            self.class.as_str(),
            self.detail
        )
    }
}

impl OptionsRec<'_> {
    /// Formats the `O` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(out, "O\t{}\t{}\t", self.game, self.k)?;
        for (i, &opt) in self.options.iter().enumerate() {
            if i > 0 {
                out.write_char(',')?;
            }
            write!(out, "{opt:016x}")?;
        }
        Ok(())
    }
}

impl ProjectionBytesRec<'_> {
    /// Formats the `P` line (no trailing newline).
    pub fn write<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        write!(out, "P\t{}\t{}\t", self.game, self.k)?;
        for &b in self.bytes {
            write!(out, "{b:02x}")?;
        }
        Ok(())
    }
}

/// Payment records (`M`): the script a leader wrote and a follower reads.
#[path = "trace/pay.rs"]
mod pay;
pub use pay::{PayRec, parse_pay, write_pay};

/// Pool records (`Y`): each seat's mana pool at a sync point (verbose side data).
#[path = "trace/pool.rs"]
mod pool;
pub use pool::{PoolRec, parse_pool};

/// Hidden-zone records (`L`): each seat's hand and library refs at a sync point (verbose side data).
#[path = "trace/zones.rs"]
mod zones;
pub use zones::{ZonesRec, parse_zones};

/// Layer results records (`C`, `F`): each permanent's characteristics.
#[path = "trace/chars.rs"]
mod chars;
pub use chars::{
    CharsBytesRec, CharsRec, PermChars, chars_byte_len, chars_bytes, chars_hash, parse_chars,
};

/// Parses one trace line (with or without a trailing `\n` or `\r\n`).
pub fn parse_line(line: &str) -> Result<Record<'_>, TraceError> {
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.is_empty() {
        return Err(TraceError::EmptyLine);
    }
    if let Some(rest) = line.strip_prefix("# ") {
        return parse_header(rest).map(Record::Header);
    }
    let mut it = line.split('\t');
    let tag = it.next().ok_or(TraceError::EmptyLine)?;
    match tag {
        "D" => parse_decision(&mut it).map(Record::Decision),
        "S" => parse_sync(&mut it).map(Record::Sync),
        "E" => parse_end(&mut it).map(Record::End),
        "X" => parse_exception(&mut it).map(Record::Exception),
        "O" => parse_options_raw(&mut it),
        "P" => parse_projection_raw(&mut it),
        "Y" => parse_pool(line).map(Record::Pool),
        "L" => parse_zones(line).map(Record::Zones),
        "B" => parse_bot_view(&mut it).map(Record::BotView),
        "U" => parse_view_raw(&mut it),
        _ => Err(TraceError::UnknownTag),
    }
}

fn parse_header(rest: &str) -> Result<Header<'_>, TraceError> {
    let mut engine = None;
    let mut commit = None;
    let mut policy = None;
    let mut view = ViewMode::Masked;
    let mut start = None;
    let mut seats = None;
    let mut trace = 1u8;
    let mut pay = None;
    for tok in rest.split_ascii_whitespace() {
        let (k, v) = tok.split_once('=').ok_or(TraceError::InvalidHeader)?;
        match k {
            "engine" => engine = Some(v),
            "commit" => commit = Some(v),
            "policy" => policy = Some(v),
            "view" => view = ViewMode::parse(v).ok_or(TraceError::InvalidViewMode)?,
            "start" => start = Some(v),
            "seats" => seats = Some(parse_u8(v)?),
            "trace" => trace = parse_u8(v)?,
            "pay" => pay = Some(PayRole::parse(v).ok_or(TraceError::InvalidHeader)?),
            _ => {}
        }
    }
    Ok(Header {
        engine: engine.ok_or(TraceError::InvalidHeader)?,
        commit: commit.ok_or(TraceError::InvalidHeader)?,
        policy: policy.ok_or(TraceError::InvalidHeader)?,
        view,
        start: start.ok_or(TraceError::InvalidHeader)?,
        seats: seats.ok_or(TraceError::InvalidHeader)?,
        trace,
        pay,
    })
}

fn next_field<'a>(it: &mut core::str::Split<'a, char>) -> Result<&'a str, TraceError> {
    it.next().ok_or(TraceError::WrongFieldCount)
}

fn ensure_end(it: &mut core::str::Split<'_, char>) -> Result<(), TraceError> {
    if it.next().is_some() {
        Err(TraceError::WrongFieldCount)
    } else {
        Ok(())
    }
}

fn parse_decision(it: &mut core::str::Split<'_, char>) -> Result<DecisionRec, TraceError> {
    let rec = DecisionRec {
        game: parse_u32(next_field(it)?)?,
        k: parse_u32(next_field(it)?)?,
        seat: parse_u8(next_field(it)?)?,
        kind: parse_u8(next_field(it)?)?,
        purpose: parse_hex64(next_field(it)?)?,
        n: parse_u16(next_field(it)?)?,
        options_hash: parse_hex64(next_field(it)?)?,
        chosen: parse_u16(next_field(it)?)?,
        action: parse_hex64(next_field(it)?)?,
    };
    ensure_end(it)?;
    Ok(rec)
}

fn parse_sync(it: &mut core::str::Split<'_, char>) -> Result<SyncRec, TraceError> {
    let rec = SyncRec {
        game: parse_u32(next_field(it)?)?,
        k: parse_u32(next_field(it)?)?,
        projection_hash: parse_hex64(next_field(it)?)?,
    };
    ensure_end(it)?;
    Ok(rec)
}

fn parse_end(it: &mut core::str::Split<'_, char>) -> Result<EndRec, TraceError> {
    let rec = EndRec {
        game: parse_u32(next_field(it)?)?,
        winner: parse_i8(next_field(it)?)?,
        turns: parse_u32(next_field(it)?)?,
        canonical_decisions: parse_u32(next_field(it)?)?,
        native_decisions: parse_u32(next_field(it)?)?,
        elided: parse_u32(next_field(it)?)?,
    };
    ensure_end(it)?;
    Ok(rec)
}

fn parse_exception<'a>(
    it: &mut core::str::Split<'a, char>,
) -> Result<ExceptionRec<'a>, TraceError> {
    let game = parse_u32(next_field(it)?)?;
    let k = parse_u32(next_field(it)?)?;
    let class = ExceptionClass::parse(next_field(it)?).ok_or(TraceError::InvalidExceptionClass)?;
    let detail = next_field(it)?;
    ensure_end(it)?;
    Ok(ExceptionRec {
        game,
        k,
        class,
        detail,
    })
}

fn parse_options_raw<'a>(it: &mut core::str::Split<'a, char>) -> Result<Record<'a>, TraceError> {
    let game = parse_u32(next_field(it)?)?;
    let k = parse_u32(next_field(it)?)?;
    let raw = next_field(it)?;
    ensure_end(it)?;
    Ok(Record::OptionsRaw { game, k, raw })
}

fn parse_bot_view(it: &mut core::str::Split<'_, char>) -> Result<BotViewRec, TraceError> {
    let rec = BotViewRec {
        game: parse_u32(next_field(it)?)?,
        k: parse_u32(next_field(it)?)?,
        view_hash: parse_hex64(next_field(it)?)?,
    };
    ensure_end(it)?;
    Ok(rec)
}

fn parse_view_raw<'a>(it: &mut core::str::Split<'a, char>) -> Result<Record<'a>, TraceError> {
    let game = parse_u32(next_field(it)?)?;
    let k = parse_u32(next_field(it)?)?;
    let raw = next_field(it)?;
    ensure_end(it)?;
    Ok(Record::ViewRaw { game, k, raw })
}

fn parse_projection_raw<'a>(it: &mut core::str::Split<'a, char>) -> Result<Record<'a>, TraceError> {
    let game = parse_u32(next_field(it)?)?;
    let k = parse_u32(next_field(it)?)?;
    let raw = next_field(it)?;
    ensure_end(it)?;
    Ok(Record::ProjectionRaw { game, k, raw })
}

/// Decodes a comma-separated list of 16-digit lowercase hex actions (from an
/// `O` record) into caller buffer `out`, returning the count written.
pub fn parse_options_into(raw: &str, out: &mut [u64]) -> Result<usize, TraceError> {
    if raw.is_empty() {
        return Ok(0);
    }
    let mut n = 0usize;
    for tok in raw.split(',') {
        if n >= out.len() {
            return Err(TraceError::BufferTooSmall);
        }
        out[n] = parse_hex64(tok)?;
        n += 1;
    }
    Ok(n)
}

/// Decodes lowercase hex bytes (from a `P` record) into caller buffer `out`,
/// returning the byte count written.
pub fn parse_hex_bytes_into(raw: &str, out: &mut [u8]) -> Result<usize, TraceError> {
    let b = raw.as_bytes();
    if !b.len().is_multiple_of(2) {
        return Err(TraceError::InvalidHex);
    }
    let n = b.len() / 2;
    if n > out.len() {
        return Err(TraceError::BufferTooSmall);
    }
    for i in 0..n {
        let hi = hex_nibble(b[2 * i])?;
        let lo = hex_nibble(b[2 * i + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Ok(n)
}

/// Parses a 16-character lowercase hex `u64`.
pub fn parse_hex64(s: &str) -> Result<u64, TraceError> {
    let b = s.as_bytes();
    if b.len() != 16 {
        return Err(TraceError::InvalidHex);
    }
    let mut v = 0u64;
    for &c in b {
        v = (v << 4) | u64::from(hex_nibble(c)?);
    }
    Ok(v)
}

fn hex_nibble(c: u8) -> Result<u8, TraceError> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        _ => Err(TraceError::InvalidHex),
    }
}

fn parse_u8(s: &str) -> Result<u8, TraceError> {
    s.parse::<u8>().map_err(|_| TraceError::InvalidInt)
}

fn parse_i8(s: &str) -> Result<i8, TraceError> {
    s.parse::<i8>().map_err(|_| TraceError::InvalidInt)
}

fn parse_u16(s: &str) -> Result<u16, TraceError> {
    s.parse::<u16>().map_err(|_| TraceError::InvalidInt)
}

fn parse_u32(s: &str) -> Result<u32, TraceError> {
    s.parse::<u32>().map_err(|_| TraceError::InvalidInt)
}

#[cfg(feature = "std")]
impl Header<'_> {
    /// Writes the header line plus `\n` to a `std::io::Write` sink.
    pub fn write_line_io<W: std::io::Write>(&self, out: &mut W) -> std::io::Result<()> {
        let mut s = std::string::String::new();
        let _ = self.write(&mut s);
        s.push('\n');
        out.write_all(s.as_bytes())
    }
}
