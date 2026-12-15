//! `gxsearch/1`: offline search-statistics and legal-candidate trajectory
//! stream beside `gxgame/1` ([`crate::game`]) and `gxtrain/1` ([`crate::train`]).
//! Design: `§8` offline trajectory recording; `gx-log` in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! ```text
//! file     = "gxsearch" major:u16 minor:u16 frame*
//! frame    = len:u32 body check:u64            check: FNV-1a 64 over `body`
//! decision = 1:u8 game_id:var decision_ordinal:var seat:u8 turn:var step:u8
//!            decision_kind:u8 topic:var chosen_idx:var cands:var action:u32*cands
//!            sims:var root_value_q15:i16*8 (visits:var q_value:zz prior:var)*cands
//! outcome  = 2:u8 game_id:var seats:u8 outcome_mask:u8 turns:var decisions:var
//!            seed:var replay_digest:u64
//! ```

use std::io::{self, ErrorKind, Read, Write};

use super::{unzz, zz};
use crate::game::{Cur, fnv64, var};

pub const MAGIC: [u8; 8] = *b"gxsearch";
pub const MAJOR: u16 = 1;
pub const MINOR: u16 = 0;
pub const MAX_SEATS: usize = 8;

const TAG_DECISION: u8 = 1;
const TAG_GAME_END: u8 = 2;
const MAX_FRAME: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DecisionHeader {
    pub game_id: u64,
    pub decision_ordinal: u64,
    pub seat: u8,
    pub turn: u32,
    pub step: u8,
    pub decision_kind: u8,
    pub topic: u32,
    pub chosen_idx: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CandStat {
    pub visits: u32,
    pub q_value: i32,
    pub prior: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchStats {
    pub sims: u32,
    pub root_value_q15: [i16; MAX_SEATS],
    pub cand_stats: Vec<CandStat>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecisionRecord {
    pub header: DecisionHeader,
    pub candidates: Vec<u32>,
    pub stats: SearchStats,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameOutcome {
    pub game_id: u64,
    pub seats: u8,
    pub outcome_mask: u8,
    pub turns: u32,
    pub decisions: u64,
    pub seed: u64,
    pub replay_digest: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    Decision(DecisionRecord),
    GameEnd(GameOutcome),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    Format,
    Major(u16),
    Digest(usize),
    Frame(usize),
    Truncated(usize),
    Unfit(&'static str),
    Io(ErrorKind),
}

/// FNV-1a 64 digest of one `gxgame/1` game frame, for [`GameOutcome::replay_digest`].
pub fn game_replay_digest(g: &crate::game::Game) -> u64 {
    let mut b = Vec::new();
    crate::game::frame(g, &mut b);
    fnv64(&b)
}

fn io_err(e: io::Error) -> Refused {
    Refused::Io(e.kind())
}

fn fit(ok: bool, field: &'static str) -> Result<(), Refused> {
    ok.then_some(()).ok_or(Refused::Unfit(field))
}

fn ok_choice(len: usize, chosen: u16) -> bool {
    (len == 0 && chosen == 0) || usize::from(chosen) < len
}

/// Streaming writer for `gxsearch/1` offline trajectory streams.
#[derive(Debug)]
pub struct Writer<W> {
    out: W,
    records: u64,
    buf: Vec<u8>,
}

impl<W: Write> Writer<W> {
    /// Writes the `gxsearch/1` magic and version preamble to `out`.
    pub fn new(mut out: W) -> Result<Self, Refused> {
        let buf = [MAGIC.as_slice(), &MAJOR.to_le_bytes(), &MINOR.to_le_bytes()].concat();
        out.write_all(&buf).map_err(io_err)?;
        let records = 0;
        Ok(Self { out, records, buf })
    }

    /// Streams one framed decision record (header, legal candidates, search stats).
    pub fn write_decision(
        &mut self,
        h: &DecisionHeader,
        cands: &[u32],
        sims: u32,
        root_q15: [i16; MAX_SEATS],
        stats: &[CandStat],
    ) -> Result<(), Refused> {
        fit(usize::from(h.seat) < MAX_SEATS, "seat")?;
        fit(stats.len() == cands.len(), "cand_stats")?;
        fit(ok_choice(cands.len(), h.chosen_idx), "chosen_idx")?;
        let b = &mut self.buf;
        b.clear();
        b.push(TAG_DECISION);
        var(b, h.game_id);
        var(b, h.decision_ordinal);
        b.push(h.seat);
        var(b, u64::from(h.turn));
        b.extend([h.step, h.decision_kind]);
        var(b, u64::from(h.topic));
        var(b, u64::from(h.chosen_idx));
        var(b, cands.len() as u64);
        cands.iter().for_each(|c| b.extend(c.to_le_bytes()));
        var(b, u64::from(sims));
        root_q15.iter().for_each(|v| b.extend(v.to_le_bytes()));
        for s in stats {
            var(b, u64::from(s.visits));
            zz(b, i64::from(s.q_value));
            var(b, u64::from(s.prior));
        }
        self.emit()
    }

    /// Streams one framed game boundary and outcome record.
    pub fn write_game_outcome(&mut self, o: &GameOutcome) -> Result<(), Refused> {
        fit((1..=8).contains(&o.seats), "seats")?;
        let mask_ok = o.seats == 8 || (o.outcome_mask >> o.seats) == 0;
        fit(mask_ok, "outcome_mask")?;
        let b = &mut self.buf;
        b.clear();
        b.push(TAG_GAME_END);
        var(b, o.game_id);
        b.extend([o.seats, o.outcome_mask]);
        var(b, u64::from(o.turns));
        var(b, o.decisions);
        var(b, o.seed);
        b.extend(o.replay_digest.to_le_bytes());
        self.emit()
    }

    fn emit(&mut self) -> Result<(), Refused> {
        fit(self.buf.len() <= MAX_FRAME, "frame")?;
        let (len, chk) = (
            (self.buf.len() as u32).to_le_bytes(),
            fnv64(&self.buf).to_le_bytes(),
        );
        for part in [&len[..], &self.buf, &chk] {
            self.out.write_all(part).map_err(io_err)?;
        }
        self.records += 1;
        Ok(())
    }

    pub fn flush(&mut self) -> Result<(), Refused> {
        self.out.flush().map_err(io_err)
    }
    pub fn records_written(&self) -> u64 {
        self.records
    }
    pub fn into_inner(self) -> W {
        self.out
    }
}

fn read_full<R: Read>(r: &mut R, mut dst: &mut [u8]) -> Result<bool, Refused> {
    while !dst.is_empty() {
        match r.read(dst) {
            Ok(0) => return Ok(false),
            Ok(n) => dst = &mut dst[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(io_err(e)),
        }
    }
    Ok(true)
}

fn le<const N: usize>(c: &mut Cur<'_>) -> Option<[u8; N]> {
    c.take(N)?.try_into().ok()
}

fn parse_decision(b: &[u8], minor: u16) -> Option<DecisionRecord> {
    let mut c = Cur { b, at: 0 };
    let header = DecisionHeader {
        game_id: c.var()?,
        decision_ordinal: c.var()?,
        seat: c.u8()?,
        turn: c.small()?,
        step: c.u8()?,
        decision_kind: c.u8()?,
        topic: c.small()?,
        chosen_idx: c.small()?,
    };
    let n: usize = c.small()?;
    if n > b.len() / 4 {
        return None;
    }
    let candidates = (0..n)
        .map(|_| Some(u32::from_le_bytes(le(&mut c)?)))
        .collect::<Option<_>>()?;
    let sims: u32 = c.small()?;
    let mut root_value_q15 = [0i16; MAX_SEATS];
    for s in &mut root_value_q15 {
        *s = i16::from_le_bytes(le(&mut c)?);
    }
    let mut cand_stats = Vec::with_capacity(n);
    for _ in 0..n {
        cand_stats.push(CandStat {
            visits: c.small()?,
            q_value: i32::try_from(unzz(c.var()?)).ok()?,
            prior: c.small()?,
        });
    }
    let ok = header.seat < 8 && ok_choice(n, header.chosen_idx) && (c.done() || minor > MINOR);
    let stats = SearchStats {
        sims,
        root_value_q15,
        cand_stats,
    };
    ok.then_some(DecisionRecord {
        header,
        candidates,
        stats,
    })
}

fn parse_outcome(b: &[u8], minor: u16) -> Option<GameOutcome> {
    let mut c = Cur { b, at: 0 };
    let o = GameOutcome {
        game_id: c.var()?,
        seats: c.u8()?,
        outcome_mask: c.u8()?,
        turns: c.small()?,
        decisions: c.var()?,
        seed: c.var()?,
        replay_digest: c.u64()?,
    };
    let mask_ok = o.seats == 8 || (o.outcome_mask >> o.seats) == 0;
    ((1..=8).contains(&o.seats) && mask_ok && (c.done() || minor > MINOR)).then_some(o)
}

/// Standalone offline streaming reader and iterator over `gxsearch/1` records.
#[derive(Debug)]
pub struct Reader<R> {
    inner: R,
    minor: u16,
    records: usize,
    done: bool,
    buf: Vec<u8>,
}

impl<R: Read> Reader<R> {
    /// Opens a `gxsearch/1` stream, verifying magic and major version.
    pub fn new(mut inner: R) -> Result<Self, Refused> {
        let mut pre = [0u8; 12];
        if !read_full(&mut inner, &mut pre)? || pre[..8] != MAGIC {
            return Err(Refused::Format);
        }
        let major = u16::from_le_bytes([pre[8], pre[9]]);
        let minor = u16::from_le_bytes([pre[10], pre[11]]);
        if major != MAJOR {
            return Err(Refused::Major(major));
        }
        let (records, done, buf) = (0, false, Vec::new());
        Ok(Self {
            inner,
            minor,
            records,
            done,
            buf,
        })
    }

    pub fn minor(&self) -> u16 {
        self.minor
    }
    pub fn records_read(&self) -> usize {
        self.records
    }

    fn next_record(&mut self) -> Result<Option<Record>, Refused> {
        let idx = self.records;
        let mut lb = [0u8; 4];
        if !read_full(&mut self.inner, &mut lb[..1])? {
            return Ok(None);
        }
        if !read_full(&mut self.inner, &mut lb[1..])? {
            return Err(Refused::Truncated(idx));
        }
        let len = u32::from_le_bytes(lb) as usize;
        if len == 0 || len > MAX_FRAME {
            return Err(Refused::Frame(idx));
        }
        self.buf.clear();
        let got = self
            .inner
            .by_ref()
            .take(len as u64)
            .read_to_end(&mut self.buf);
        let mut chk = [0u8; 8];
        if got.map_err(io_err)? != len || !read_full(&mut self.inner, &mut chk)? {
            return Err(Refused::Truncated(idx));
        }
        if fnv64(&self.buf) != u64::from_le_bytes(chk) {
            return Err(Refused::Digest(idx));
        }
        let (&tag, p) = self.buf.split_first().ok_or(Refused::Frame(idx))?;
        let m = self.minor;
        let rec = match tag {
            TAG_DECISION => Record::Decision(parse_decision(p, m).ok_or(Refused::Frame(idx))?),
            TAG_GAME_END => Record::GameEnd(parse_outcome(p, m).ok_or(Refused::Frame(idx))?),
            _ => return Err(Refused::Frame(idx)),
        };
        self.records += 1;
        Ok(Some(rec))
    }
}

impl<R: Read> Iterator for Reader<R> {
    type Item = Result<Record, Refused>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let res = self.next_record().transpose();
        self.done = !matches!(res, Some(Ok(_)));
        res
    }
}

/// Strictly decodes an entire `gxsearch/1` buffer into records.
pub fn read(bytes: &[u8]) -> Result<Vec<Record>, Refused> {
    Reader::new(bytes)?.collect()
}
