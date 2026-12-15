//! `gxtrain/1`: the training record of a run, one file per run, one frame per
//! game, beside the run's `gxgame/1` decision record ([`crate::game`]).
//!
//! Design: the nets design page's G5 (`gxtrain/1`, the training sidecar) and
//! the module map row `gx-log` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A sample is one searched decision as the answering seat saw it: its
//! encoder's state rows (each block's rows up to its count) and option rows,
//! the search's root candidates (the option each one is, its visits, the prior
//! it searched with, its Q for the searching seat), the root value per seat,
//! and the option chosen. The game's frame ends the samples with what only
//! the end knows: each seat's place and result share (the value target), and
//! the turn each seat left. The seed, rotation, decision ordinal and turn
//! name a sample, so a trainer can drop duplicates and split by seed block.
//!
//! ```text
//! file   = "gxtrain" major:u16 minor:u16 header frame*
//! header = len:var commit:str cards:str label:str record:u64 encoder:str
//!          hash:u64 seats:u8 one:var blocks:u8 shape*blocks options:shape
//!          sight:str?
//! shape  = name:str width:var max:var
//! frame  = len:var game check:u64           check: FNV-1a 64 over `game`
//! game   = seed:var rotation:u8 end:u8 turn:var place2:u8*seats
//!          share:var*seats left:var*seats samples:var sample*
//! sample = len:var at:var turn:var seat:u8 choice:var rows:var*blocks zz*
//!          options:var zz* cands:var cand* value:zz*seats random:var?
//! cand   = option:var visits:var prior:var q:zz
//! random = 0 for none, else the marked candidate's index in `cands` plus 1
//! var    = unsigned LEB128;  zz = zigzag, then var;  str = len:var UTF-8
//! ```
//!
//! Identity is in the header, never per sample: the commit, the card release,
//! the recorded seat's settings label, the digest of the paired `gxgame/1`
//! file's header ([`record_digest`]), the encoder's name and schema hash, and
//! each block's width and row bound. A sample's `at` counts the game's
//! decisions before it, written as the step from the last sample's; `one` is
//! the pot (the unit of shares, priors, Q and value).
//!
//! **Cells are zigzag varints, not `i32`s.** The width comes from the header,
//! so a row is its cells alone, and only counted rows are written. Encoder
//! cells are flags, counts, small enumerations, row references and `-1` for
//! none: one byte each, where a fixed `i32` is four; card ids and life totals
//! take two. Measured on `rows/2` over every decision of two real four-seat
//! Commander games (800 samples, 692 counted cells and 1.5 candidates a
//! sample): 769 bytes a sample, 0.28 of the cells as `i32`s, and `zstd -3`
//! takes the file to 21 bytes a sample. At rest, training records use zstd
//! (`.gxtrain.zst`, [`ZstdWriter`]); readers accept zstd and legacy raw files.
//!
//! Each game is one checked frame, so a run killed mid-write loses its last
//! game only: [`read`] stops at a torn tail and says how many bytes it
//! dropped. A sample has its length in front, so a later minor version may
//! append fields to it that this reader skips.
//!
//! **Minor 1** appends `random` to each sample: which root candidate the
//! search drew at random from the moves its limit cut (`cand_random`,
//! `Outcome::root_random`), so a trainer can tell it from the search's own
//! picks: its visits are the budget's, not a judgement. A file is minor 1
//! only when its writer marks ([`Writer::marking`], [`header_marked`]); any
//! other file is byte for byte a minor 0 file, and a reader of one sees
//! `random == None`.
//!
//! **Minor 2** appends `sight:str` to the header, after the option block: what a
//! search that saw the cards was given (`masked`, `hands` or `peek`; research
//! arms, `pair`'s `clair-` names). The samples are what a seat may see, as in
//! any file; the mark says only what the search that chose them was shown. A
//! file of minor 2 holds minor 1 samples (each ends with `random`). A reader
//! of minor 1 skips the field; [`sight`] reads it, and a file of minor 0 or 1
//! has none. [`header_sighted`] writes the opening bytes of such a file.

use crate::game::{Cur, End, fnv64, framed, text, var};

pub mod fast;
pub mod search;
mod zst;
pub use zst::{ZSTD_LEVEL, ZSTD_MAGIC, ZstdWriter, compress, decompress, is_zstd};

/// The file's first bytes.
pub const MAGIC: [u8; 7] = *b"gxtrain";
/// The major version: a reader refuses any other.
pub const MAJOR: u16 = 1;
/// The minor version: additions a version-1 reader may skip.
pub const MINOR: u16 = 2;

/// A block's shape: its name, cells a row, and its row bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape {
    pub name: String,
    pub width: u16,
    pub max: u16,
}

/// A run's identity: what a trainer must match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The commit the run measured.
    pub commit: String,
    /// The card release's digest.
    pub cards: String,
    /// The recorded seat's resolved settings label.
    pub label: String,
    /// [`record_digest`] of the paired `gxgame/1` file; 0 for none.
    pub record: u64,
    /// The encoder's registry name (`rows/2`).
    pub encoder: String,
    /// Its schema hash.
    pub hash: u64,
    /// Seats a game.
    pub seats: u8,
    /// The pot: the unit of shares, priors, Q and value.
    pub one: u64,
    /// The state blocks, in the encoder's order.
    pub blocks: Vec<Shape>,
    /// The option block.
    pub options: Shape,
}

/// A root candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cand {
    /// Its option row.
    pub option: u16,
    /// Its visits; a held-back candidate is kept with 0.
    pub visits: u32,
    /// The prior it was searched with, in pot units.
    pub prior: u32,
    /// Its value for the searching seat, in pot units (`Outcome::root_q`).
    pub q: i64,
}

/// One searched decision, as the writer takes it.
#[derive(Clone, Copy, Debug)]
pub struct Decision<'a> {
    /// The game's decisions before this one.
    pub at: u64,
    pub turn: u32,
    /// The viewing seat (the answering seat for decision samples; any live seat
    /// for non-acting view samples, which carry 0 options and `choice == 0`).
    pub seat: u8,
    /// The option chosen.
    pub choice: u16,
    /// Rows per state block.
    pub rows: &'a [u16],
    /// The state cells in the encoder's layout (`Out::cells`): block `i`
    /// holds `max` rows of `width` cells, and rows past its count are not
    /// written.
    pub cells: &'a [i32],
    /// The option rows, `width` cells each.
    pub options: &'a [i32],
    pub cands: &'a [Cand],
    /// The root value per seat, in pot units.
    pub value: &'a [i64],
}

/// One searched decision, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub at: u64,
    pub turn: u32,
    pub seat: u8,
    pub choice: u16,
    pub rows: Vec<u16>,
    /// Each block's counted rows, in block order, packed.
    pub cells: Vec<i32>,
    /// Option rows.
    pub n: u16,
    pub options: Vec<i32>,
    pub cands: Vec<Cand>,
    pub value: Vec<i64>,
    /// The index in `cands` of the candidate drawn at random (minor 1); `None`
    /// for none drawn and for a file of minor 0.
    pub random: Option<u16>,
}

/// What the end of a game knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ending {
    pub seed: u64,
    pub rotation: u8,
    pub end: End,
    /// The turn number at the end.
    pub turn: u32,
    /// Each seat's place, doubled (as `gxgame/1`).
    pub place2: Vec<u8>,
    /// Each seat's result share, in pot units: the value target.
    pub shares: Vec<u64>,
    /// The turn each seat left; 0 for a seat that did not.
    pub left: Vec<u32>,
}

/// One game, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub result: Ending,
    pub samples: Vec<Sample>,
}

/// Why a file is refused, or a decision not written, by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not a `gxtrain` file.
    Format,
    /// A major version this reader does not know.
    Major(u16),
    /// The header does not parse.
    Header,
    /// Frame `n` (from 0) is complete but fails its check.
    Digest(usize),
    /// Frame `n` checks but does not parse.
    Frame(usize),
    /// Recorded with another encoder.
    Encoder { record: String, ours: String },
    /// The encoder's schema hash differs.
    Hash { record: u64, ours: u64 },
    /// Block `block` (the option block is `blocks.len()`) has another shape.
    Shape { block: usize },
    /// A decision or result that does not fit the header, by its field.
    Unfit(&'static str),
}

/// A file read: the header, every complete game, the bytes of a torn last
/// frame, and the digest of what was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    pub header: Header,
    pub games: Vec<Game>,
    pub torn: usize,
    /// FNV-1a 64 over the file less its torn tail: the trainer's cache key.
    pub digest: u64,
}

fn zz(out: &mut Vec<u8>, v: i64) {
    var(out, ((v << 1) ^ (v >> 63)) as u64);
}

#[inline(always)]
fn unzz(u: u64) -> i64 {
    (u >> 1) as i64 ^ -((u & 1) as i64)
}

fn shape(b: &mut Vec<u8>, s: &Shape) {
    text(b, &s.name);
    var(b, u64::from(s.width));
    var(b, u64::from(s.max));
}

/// The file's opening bytes: magic, version 1.0 and header.
pub fn header(h: &Header, out: &mut Vec<u8>) {
    opening(h, 0, out);
}

/// The opening bytes of a file whose samples carry `random` (minor 1).
pub fn header_marked(h: &Header, out: &mut Vec<u8>) {
    opening(h, 1, out);
}

/// The opening bytes of a file (minor 2) whose search saw the cards, `sight`
/// naming how; its samples carry `random`, so pair it with [`Writer::marking`].
pub fn header_sighted(h: &Header, sight: &str, out: &mut Vec<u8>) {
    opening_with(h, 2, Some(sight), out);
}

fn opening(h: &Header, minor: u16, out: &mut Vec<u8>) {
    opening_with(h, minor, None, out);
}

fn opening_with(h: &Header, minor: u16, sight: Option<&str>, out: &mut Vec<u8>) {
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&MAJOR.to_le_bytes());
    out.extend_from_slice(&minor.to_le_bytes());
    let mut b = Vec::new();
    text(&mut b, &h.commit);
    text(&mut b, &h.cards);
    text(&mut b, &h.label);
    b.extend_from_slice(&h.record.to_le_bytes());
    text(&mut b, &h.encoder);
    b.extend_from_slice(&h.hash.to_le_bytes());
    b.push(h.seats);
    var(&mut b, h.one);
    b.push(h.blocks.len() as u8);
    for s in &h.blocks {
        shape(&mut b, s);
    }
    shape(&mut b, &h.options);
    if let Some(sight) = sight {
        text(&mut b, sight);
    }
    framed(out, &b, false);
}

/// The digest a training record names its decision record by: FNV-1a 64
/// over the `gxgame/1` file's opening bytes ([`crate::game::header`]).
pub fn record_digest(h: &crate::game::Header) -> u64 {
    let mut b = Vec::new();
    crate::game::header(h, &mut b);
    fnv64(&b)
}

/// One game's frame under construction: samples as they are searched, then
/// [`Writer::finish`] with the result.
#[derive(Debug, Default)]
pub struct Writer {
    body: Vec<u8>,
    sample: Vec<u8>,
    n: u64,
    last: u64,
    marks: bool,
}

impl Writer {
    /// A writer of minor 1 samples (each ends with `random`); pair it with
    /// [`header_marked`].
    pub fn marking() -> Writer {
        Writer {
            marks: true,
            ..Writer::default()
        }
    }

    /// Appends `d` with no candidate marked.
    pub fn sample(&mut self, h: &Header, d: &Decision<'_>) -> Result<(), Refused> {
        self.sample_marked(h, d, None)
    }

    /// Appends `d`, with the candidate index `random` marked as the random
    /// one, or refuses it by the field that does not fit `h`.
    pub fn sample_marked(
        &mut self,
        h: &Header,
        d: &Decision<'_>,
        random: Option<u16>,
    ) -> Result<(), Refused> {
        let seats = usize::from(h.seats);
        let ow = usize::from(h.options.width);
        let n = d.options.len() / ow.max(1);
        let unfit = |ok: bool, what| {
            if ok {
                Ok(())
            } else {
                Err(Refused::Unfit(what))
            }
        };
        unfit(d.at >= self.last || self.n == 0, "at")?;
        unfit(d.seat < h.seats, "seat")?;
        unfit(d.rows.len() == h.blocks.len(), "rows")?;
        unfit(ow > 0 && d.options.len() == n * ow, "options")?;
        unfit(n <= usize::from(h.options.max), "options")?;
        unfit(
            if n == 0 {
                d.choice == 0
            } else {
                usize::from(d.choice) < n
            },
            "choice",
        )?;
        unfit(d.value.len() == seats, "value")?;
        unfit(d.cands.iter().all(|c| usize::from(c.option) < n), "cands")?;
        let drawn = random.is_none_or(|i| self.marks && usize::from(i) < d.cands.len());
        unfit(drawn, "random")?;
        let cells: usize = h
            .blocks
            .iter()
            .map(|s| usize::from(s.width) * usize::from(s.max))
            .sum();
        unfit(d.cells.len() == cells, "cells")?;
        let ok = h.blocks.iter().zip(d.rows).all(|(s, r)| r <= &s.max);
        unfit(ok, "rows")?;
        let b = &mut self.sample;
        b.clear();
        var(b, d.at - if self.n == 0 { 0 } else { self.last });
        var(b, u64::from(d.turn));
        b.push(d.seat);
        var(b, u64::from(d.choice));
        for r in d.rows {
            var(b, u64::from(*r));
        }
        let mut at = 0;
        for (s, r) in h.blocks.iter().zip(d.rows) {
            let w = usize::from(s.width);
            for c in &d.cells[at..at + usize::from(*r) * w] {
                zz(b, i64::from(*c));
            }
            at += w * usize::from(s.max);
        }
        var(b, n as u64);
        for c in d.options {
            zz(b, i64::from(*c));
        }
        var(b, d.cands.len() as u64);
        for c in d.cands {
            var(b, u64::from(c.option));
            var(b, u64::from(c.visits));
            var(b, u64::from(c.prior));
            zz(b, c.q);
        }
        for v in d.value {
            zz(b, *v);
        }
        if self.marks {
            var(b, random.map_or(0, |i| u64::from(i) + 1));
        }
        framed(&mut self.body, b, false);
        self.n += 1;
        self.last = d.at;
        Ok(())
    }

    /// Samples appended since the last finish.
    pub fn samples(&self) -> u64 {
        self.n
    }

    /// Writes the game's frame to `out` and starts the next game.
    pub fn finish(&mut self, h: &Header, r: &Ending, out: &mut Vec<u8>) -> Result<(), Refused> {
        let seats = usize::from(h.seats);
        let fits = r.place2.len() == seats && r.shares.len() == seats && r.left.len() == seats;
        if !fits {
            return Err(Refused::Unfit("result"));
        }
        let mut g = Vec::with_capacity(self.body.len() + 16 + 8 * seats);
        var(&mut g, r.seed);
        g.extend_from_slice(&[r.rotation, r.end as u8]);
        var(&mut g, u64::from(r.turn));
        g.extend_from_slice(&r.place2);
        for s in &r.shares {
            var(&mut g, *s);
        }
        for t in &r.left {
            var(&mut g, u64::from(*t));
        }
        var(&mut g, self.n);
        g.extend_from_slice(&self.body);
        framed(out, &g, true);
        self.body.clear();
        (self.n, self.last) = (0, 0);
        Ok(())
    }
}

impl Header {
    /// Refuses a trainer's encoder by name: another name, schema hash, or
    /// block shape (`widths`: the state blocks', then the option block's).
    pub fn check(&self, encoder: &str, hash: u64, widths: &[u16]) -> Result<(), Refused> {
        if self.encoder != encoder {
            return Err(Refused::Encoder {
                record: self.encoder.clone(),
                ours: encoder.to_owned(),
            });
        }
        if self.hash != hash {
            return Err(Refused::Hash {
                record: self.hash,
                ours: hash,
            });
        }
        let rec: Vec<u16> = self
            .blocks
            .iter()
            .chain([&self.options])
            .map(|s| s.width)
            .collect();
        match (0..rec.len().max(widths.len())).find(|&i| rec.get(i) != widths.get(i)) {
            Some(block) => Err(Refused::Shape { block }),
            None => Ok(()),
        }
    }
}

fn parse_shape(c: &mut Cur<'_>) -> Option<Shape> {
    Some(Shape {
        name: c.text()?,
        width: c.small()?,
        max: c.small()?,
    })
}

fn parse_header(b: &[u8], minor: u16) -> Option<Header> {
    parse_opening(b, minor).map(|(h, _)| h)
}

/// What a file's search saw (`masked`, `hands` or `peek`), when its header
/// (minor 2) says it saw the cards; `None` for any other file or a refused one.
pub fn sight(bytes: &[u8]) -> Option<String> {
    let raw = decompress(bytes).ok()?;
    let mut c = Cur { b: &raw, at: 0 };
    (c.take(MAGIC.len())? == &MAGIC[..]).then_some(())?;
    let major = u16::from_le_bytes(c.take(2)?.try_into().ok()?);
    let minor = u16::from_le_bytes(c.take(2)?.try_into().ok()?);
    let n: usize = c.small()?;
    (major == MAJOR).then_some(())?;
    parse_opening(c.take(n)?, minor)?.1
}

fn parse_opening(b: &[u8], minor: u16) -> Option<(Header, Option<String>)> {
    let mut c = Cur { b, at: 0 };
    let (commit, cards, label) = (c.text()?, c.text()?, c.text()?);
    let record = c.u64()?;
    let (encoder, hash) = (c.text()?, c.u64()?);
    let (seats, one) = (c.u8()?, c.var()?);
    let n = c.u8()?;
    let blocks = (0..n).map(|_| parse_shape(&mut c)).collect::<Option<_>>()?;
    let options = parse_shape(&mut c)?;
    let h = Header {
        commit,
        cards,
        label,
        record,
        encoder,
        hash,
        seats,
        one,
        blocks,
        options,
    };
    let sight = if minor >= 2 && !c.done() {
        Some(c.text()?)
    } else {
        None
    };
    ((c.done() || minor > MINOR) && h.options.width > 0).then_some((h, sight))
}

fn zzs<T: TryFrom<i64>>(c: &mut Cur<'_>, n: usize) -> Option<Vec<T>> {
    (0..n).map(|_| T::try_from(unzz(c.var()?)).ok()).collect()
}

fn parse_sample(b: &[u8], h: &Header, minor: u16, last: u64) -> Option<Sample> {
    let mut c = Cur { b, at: 0 };
    let (at, turn) = (last.checked_add(c.var()?)?, c.small()?);
    let (seat, choice): (u8, u16) = (c.u8()?, c.small()?);
    let rows = (0..h.blocks.len())
        .map(|_| c.small())
        .collect::<Option<Vec<u16>>>()?;
    if h.blocks.iter().zip(&rows).any(|(s, r)| *r > s.max) {
        return None;
    }
    let cells = h.blocks.iter().zip(&rows);
    let cells = zzs(
        &mut c,
        cells
            .map(|(s, r)| usize::from(s.width) * usize::from(*r))
            .sum(),
    )?;
    let n: u16 = c.small()?;
    let options = zzs(&mut c, usize::from(n) * usize::from(h.options.width))?;
    let k: usize = c.small()?;
    let mut cands = Vec::with_capacity(k.min(b.len()));
    for _ in 0..k {
        let (option, visits, prior) = (c.small()?, c.small()?, c.small()?);
        let q = unzz(c.var()?);
        cands.push(Cand {
            option,
            visits,
            prior,
            q,
        });
    }
    let value = zzs(&mut c, usize::from(h.seats))?;
    let random = if minor >= 1 && !c.done() {
        let r: u16 = c.small()?;
        if usize::from(r) > cands.len() {
            return None;
        }
        r.checked_sub(1)
    } else {
        None
    };
    let choice_ok = if n == 0 { choice == 0 } else { choice < n };
    let ok = seat < h.seats && choice_ok && cands.iter().all(|c| c.option < n);
    (ok && n <= h.options.max && (c.done() || minor > MINOR)).then_some(Sample {
        at,
        turn,
        seat,
        choice,
        rows,
        cells,
        n,
        options,
        cands,
        value,
        random,
    })
}

fn parse_game(b: &[u8], h: &Header, minor: u16) -> Option<Game> {
    let seats = usize::from(h.seats);
    let mut c = Cur { b, at: 0 };
    let seed = c.var()?;
    let [rotation, end] = c.take(2)?.try_into().ok()?;
    let end = [End::Over, End::Capped, End::Stalled]
        .get(usize::from(end))
        .copied()?;
    let turn = c.small()?;
    let place2 = c.take(seats)?.to_vec();
    let shares = (0..seats).map(|_| c.var()).collect::<Option<_>>()?;
    let left = (0..seats).map(|_| c.small()).collect::<Option<_>>()?;
    let n: usize = c.small()?;
    let mut samples = Vec::with_capacity(n.min(b.len()));
    let mut last = 0;
    for _ in 0..n {
        let len = c.small()?;
        let s = parse_sample(c.take(len)?, h, minor, last)?;
        last = s.at;
        samples.push(s);
    }
    let result = Ending {
        seed,
        rotation,
        end,
        turn,
        place2,
        shares,
        left,
    };
    (c.done() || minor > MINOR).then_some(Game { result, samples })
}

/// Reads a whole file, invoking `on_header` once and `on_game` for each
/// complete game frame in order without retaining all games in memory.
pub fn stream_games<E>(
    bytes: &[u8],
    mut on_header: impl FnMut(&Header) -> Result<(), E>,
    mut on_game: impl FnMut(&Header, Game) -> Result<(), E>,
) -> Result<(Header, usize, u64), Result<Refused, E>> {
    let raw = decompress(bytes).map_err(Ok)?;
    let mut c = Cur { b: &raw, at: 0 };
    if c.take(MAGIC.len()) != Some(&MAGIC[..]) {
        return Err(Ok(Refused::Format));
    }
    let mut version = || c.take(2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let (major, minor) = (version(), version());
    match major {
        Some(MAJOR) => {}
        Some(m) => return Err(Ok(Refused::Major(m))),
        None => return Err(Ok(Refused::Format)),
    }
    let minor = minor.ok_or(Ok(Refused::Format))?;
    let hn: usize = c.small().ok_or(Ok(Refused::Header))?;
    let header = c
        .take(hn)
        .and_then(|b| parse_header(b, minor))
        .ok_or(Ok(Refused::Header))?;
    on_header(&header).map_err(Err)?;
    let mut n = 0usize;
    let mut end = raw.len();
    while !c.done() {
        let start = c.at;
        let body = c.small().and_then(|len: usize| c.take(len));
        let (Some(body), Some(check)) = (body, c.u64()) else {
            end = start;
            break;
        };
        if fnv64(body) != check {
            return Err(Ok(Refused::Digest(n)));
        }
        let g = parse_game(body, &header, minor).ok_or(Ok(Refused::Frame(n)))?;
        on_game(&header, g).map_err(Err)?;
        n += 1;
    }
    Ok((header, raw.len() - end, fnv64(&raw[..end])))
}

/// Reads a whole file. A frame the file ends inside is a torn tail, not a
/// refusal; a complete frame that fails its check or does not parse is.
pub fn read(bytes: &[u8]) -> Result<Read, Refused> {
    let mut games = Vec::new();
    match stream_games(
        bytes,
        |_| Ok::<(), core::convert::Infallible>(()),
        |_, g| {
            games.push(g);
            Ok(())
        },
    ) {
        Ok((header, torn, digest)) => Ok(Read {
            header,
            games,
            torn,
            digest,
        }),
        Err(Ok(r)) => Err(r),
        Err(Err(never)) => match never {},
    }
}

impl Sample {
    /// Block `i`'s counted rows, packed; empty past the last block.
    pub fn block(&self, h: &Header, i: usize) -> &[i32] {
        let w = |j: usize| usize::from(h.blocks[j].width) * usize::from(self.rows[j]);
        let at: usize = (0..i.min(self.rows.len())).map(w).sum();
        let n = if i < self.rows.len() { w(i) } else { 0 };
        &self.cells[at..at + n]
    }
}

/// What the `gxtrain` command prints of a file (`examples/gxtrain.rs`): its
/// identity and shapes, games by end, samples, mean rows a block, options and
/// candidates a sample, bytes a sample, the torn tail and the digest; or the
/// refusal, by name.
pub fn inspect(bytes: &[u8]) -> Result<String, Refused> {
    let raw = decompress(bytes)?;
    let r = read(&raw)?;
    let h = &r.header;
    let minor = raw
        .get(9..11)
        .map_or(0, |m| u16::from_le_bytes([m[0], m[1]]));
    let mut out = format!(
        "gxtrain/{MAJOR}.{minor}, commit {}, cards {}, label {}, record {:#018x}\n\
         encoder {} {:#018x}, seats {}, pot {}\n",
        h.commit, h.cards, h.label, h.record, h.encoder, h.hash, h.seats, h.one
    );
    if let Some(s) = sight(&raw) {
        out += &format!("the search saw the cards: {s}\n");
    }
    let samples: Vec<&Sample> = r.games.iter().flat_map(|g| &g.samples).collect();
    let mean = |f: &dyn Fn(&Sample) -> usize| {
        let sum: usize = samples.iter().map(|s| f(s)).sum();
        let n = samples.len().max(1);
        format!("{}.{}", sum / n, sum % n * 10 / n)
    };
    for (i, s) in h.blocks.iter().chain([&h.options]).enumerate() {
        let rows = mean(&|x: &Sample| x.rows.get(i).map_or(usize::from(x.n), |r| usize::from(*r)));
        out += &format!(
            "block {}: width {}, max {}, mean rows {rows}\n",
            s.name, s.width, s.max
        );
    }
    let ends = |e: End| r.games.iter().filter(|g| g.result.end == e).count();
    let cands = mean(&|x: &Sample| x.cands.len());
    out += &format!(
        "{} games (over {}, capped {}, stalled {}), {} samples, {cands} candidates a sample\n",
        r.games.len(),
        ends(End::Over),
        ends(End::Capped),
        ends(End::Stalled),
        samples.len()
    );
    let mut head = Vec::new();
    header(h, &mut head);
    let body = raw.len() - head.len() - r.torn;
    let each = body.checked_div(samples.len()).unwrap_or(0);
    out += &format!(
        "{} bytes: header {}, games {body} ({each} a sample), torn tail {}, digest {:#018x}",
        raw.len(),
        head.len(),
        r.torn,
        r.digest
    );
    Ok(out)
}
