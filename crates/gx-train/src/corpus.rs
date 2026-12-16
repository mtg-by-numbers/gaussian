//! The corpus: `gxtrain/1` files read into training records, and the dense
//! cache that skips the reading the next time.
//!
//! Design: the nets plan's trainer section ("a dense cache keyed by the
//! corpus digest and the encoder hash"); the record format is `gx-log`'s
//! `train` module; module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! **Refused by name, never trimmed.** A file that is not `gxtrain/1`,
//! fails a frame's check, was written by another encoder than `rows/2` or
//! `rows/4` (name, schema hash or a block's width; `Header::check`), ends in a torn frame, or
//! disagrees with the first file on seats or the pot is refused with the
//! file's path and the reason. A run still writing its file is read again
//! when it has finished.
//!
//! **The cache is a copy, keyed.** [`key`] is FNV-1a 64 over the cache's
//! format version, the encoder's name and schema hash, and each file's
//! digest in the order given (FNV-1a 64 over the file's bytes). The cache
//! file `<dir>/<key>.gxtc` holds every [`Record`] dense: fixed-width
//! little-endian fields, cells as `i32`, and an FNV-1a 64 trailer. A cache
//! file that is missing, short, of another version or key, or fails its
//! trailer is not an error: the corpus is read cold and the cache written
//! again (to a temporary name, then renamed). Cold or cached, the records
//! are equal, so a fit's weights are the same bits either way.

use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_infer::kit::Owned;
use gx_infer::mlp::ENCODER;
use gx_log::game::{End, fnv64};
use gx_log::train::{self, Header, Refused, Sample};
use std::path::{Path, PathBuf};

/// Whether `path` names a `gxtrain/1` corpus file (`.gxtrain.zst` or legacy `.gxtrain`).
pub fn is_train_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.ends_with(".gxtrain") || name.ends_with(".gxtrain.zst")
}

/// Every `*.gxtrain` and `*.gxtrain.zst` file in `dir`, sorted by name: one
/// run's records, so a replay window over the last N iterations is their
/// directories in order. A directory with none is an error, never an empty corpus.
pub fn files_in(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| is_train_file(p))
        .collect();
    v.sort();
    if v.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no .gxtrain or .gxtrain.zst file",
        ));
    }
    Ok(v)
}

/// The cache format's version: a change of [`Record`] or its layout.
pub const CACHE_VERSION: u16 = 6;

/// The cache file's first bytes.
const MAGIC: &[u8; 8] = b"gxtcache";

/// One searched decision and what it is trained toward, as dense data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The game's seed.
    pub seed: u64,
    /// The game's rotation.
    pub rotation: u8,
    /// The deciding seat: the view's seat, relative seat 0.
    pub seat: u8,
    /// How the game ended (`Over`, `Capped`, or `Stalled`).
    pub end: End,
    /// Recorded with `rows/4`: its card cells are keys, not `rows/2`'s program
    /// numbers. Every other cell means the same.
    pub keyed: bool,
    /// Rows per state block.
    pub rows: Vec<u16>,
    /// Each block's counted rows, packed in block order.
    pub cells: Vec<i32>,
    /// Option rows.
    pub n: u16,
    /// Their cells.
    pub options: Vec<i32>,
    /// Each option row's root visits, summed over the candidates that play it.
    pub visits: Vec<u32>,
    /// The search's root value per seat, absolute seats, in pot units.
    pub root: Vec<i64>,
    /// Each seat's share at the game's end, absolute seats, in pot units.
    pub shares: Vec<u64>,
    /// Turn number when this decision was taken.
    pub turn: u32,
    /// Turn number at the end of the game.
    pub end_turn: u32,
    /// Each seat's doubled placement at game end (2 = 1st, 4 = 2nd, ...), absolute seats.
    pub place2: Vec<u8>,
    /// Turn each seat left (0 if still in the game at the end), absolute seats.
    pub left: Vec<u32>,
    /// Visit-weighted mean search Q per option row (pot units; 0 when `visits[opt] == 0`).
    pub opt_q: Vec<i64>,
    /// Each option row's search prior, summed over the candidates that play it (pot units).
    pub opt_prior: Vec<u32>,
    /// Whether each option row was a candidate at the search's root (`s.cands` names it).
    /// Empty when unmarked (every option row participates in the policy softmax).
    pub cand: Vec<bool>,
}

impl Record {
    fn new(s: &Sample, g: &train::Ending, keyed: bool) -> Record {
        let n_opts = usize::from(s.n);
        let mut visits = vec![0u32; n_opts];
        let mut opt_prior = vec![0u32; n_opts];
        let mut q_weighted = vec![0i128; n_opts];
        let mut cand = vec![false; n_opts];
        for c in &s.cands {
            let idx = usize::from(c.option);
            if idx < n_opts {
                cand[idx] = true;
                visits[idx] = visits[idx].saturating_add(c.visits);
                opt_prior[idx] = opt_prior[idx].saturating_add(c.prior);
                if c.visits > 0 {
                    q_weighted[idx] += i128::from(c.q) * i128::from(c.visits);
                }
            }
        }
        let opt_q = visits
            .iter()
            .zip(&q_weighted)
            .map(|(&v, &qw)| {
                if v > 0 {
                    (qw / i128::from(v)).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
                } else {
                    0
                }
            })
            .collect();
        Record {
            seed: g.seed,
            rotation: g.rotation,
            seat: s.seat,
            end: g.end,
            keyed,
            rows: s.rows.clone(),
            cells: s.cells.clone(),
            n: s.n,
            options: s.options.clone(),
            visits,
            root: s.value.clone(),
            shares: g.shares.clone(),
            turn: s.turn,
            end_turn: g.turn,
            place2: g.place2.clone(),
            left: g.left.clone(),
            opt_q,
            opt_prior,
            cand,
        }
    }

    /// An empty reusable record buffer for zero-allocation streaming conversion.
    pub(crate) fn empty() -> Record {
        Record {
            seed: 0,
            rotation: 0,
            seat: 0,
            end: End::Over,
            keyed: false,
            rows: Vec::new(),
            cells: Vec::new(),
            n: 0,
            options: Vec::new(),
            visits: Vec::new(),
            root: Vec::new(),
            shares: Vec::new(),
            turn: 0,
            end_turn: 0,
            place2: Vec::new(),
            left: Vec::new(),
            opt_q: Vec::new(),
            opt_prior: Vec::new(),
            cand: Vec::new(),
        }
    }

    /// Populates `self` in place from a borrowed [`train::fast::SampleView`] and
    /// [`train::Ending`], reusing every `Vec`'s allocation across samples.
    pub(crate) fn reuse_from_view(
        &mut self,
        s: &train::fast::SampleView<'_>,
        g: &train::Ending,
        keyed: bool,
        q_weighted: &mut Vec<i128>,
    ) {
        let n_opts = usize::from(s.n);
        self.visits.clear();
        self.visits.resize(n_opts, 0);
        self.opt_prior.clear();
        self.opt_prior.resize(n_opts, 0);
        q_weighted.clear();
        q_weighted.resize(n_opts, 0);
        self.cand.clear();
        self.cand.resize(n_opts, false);
        for c in s.cands {
            let idx = usize::from(c.option);
            if idx < n_opts {
                self.cand[idx] = true;
                self.visits[idx] = self.visits[idx].saturating_add(c.visits);
                self.opt_prior[idx] = self.opt_prior[idx].saturating_add(c.prior);
                if c.visits > 0 {
                    q_weighted[idx] += i128::from(c.q) * i128::from(c.visits);
                }
            }
        }
        self.opt_q.clear();
        self.opt_q.reserve(n_opts);
        for (&v, &qw) in self.visits.iter().zip(q_weighted.iter()) {
            self.opt_q.push(if v > 0 {
                (qw / i128::from(v)).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
            } else {
                0
            });
        }
        self.seed = g.seed;
        self.rotation = g.rotation;
        self.seat = s.seat;
        self.end = g.end;
        self.keyed = keyed;
        self.rows.clear();
        self.rows.extend_from_slice(s.rows);
        self.cells.clear();
        self.cells.extend_from_slice(s.cells);
        self.n = s.n;
        self.options.clear();
        self.options.extend_from_slice(s.options);
        self.root.clear();
        self.root.extend_from_slice(s.value);
        self.shares.clear();
        self.shares.extend_from_slice(&g.shares);
        self.turn = s.turn;
        self.end_turn = g.turn;
        self.place2.clear();
        self.place2.extend_from_slice(&g.place2);
        self.left.clear();
        self.left.extend_from_slice(&g.left);
    }

    /// Whether this record came from a capped game with an explicit no-winner
    /// outcome (`End::Capped` and all-zero `shares`).
    pub fn is_no_winner(&self) -> bool {
        self.end == End::Capped && !self.shares.is_empty() && self.shares.iter().all(|&s| s == 0)
    }

    /// The observation: each block's rows at its place in `rows/2`'s
    /// layout, every cell past a count 0.
    pub fn obs(&self) -> Owned {
        let mut cells = vec![0; ROWS_2.cells()];
        self.write_cells(&mut cells);
        Owned {
            cells,
            rows: self.rows.clone(),
            options: self.options.clone(),
            n: self.n,
        }
    }

    /// Writes this record's state cells into a reusable `ROWS_2.cells()` buffer.
    pub fn write_cells(&self, cells: &mut [i32]) {
        cells.fill(0);
        self.write_cells_active(cells);
    }

    /// Writes only each block's counted rows into `cells` (skipping the full
    /// trailing zero-fill when callers only read active rows `0..rows[i]`).
    pub(crate) fn write_cells_active(&self, cells: &mut [i32]) {
        let mut at = 0;
        for (i, (b, &r)) in ROWS_2.blocks.iter().zip(&self.rows).enumerate() {
            let n = b.width() * usize::from(r);
            let src = self.cells.get(at..at + n).unwrap_or(&[]);
            if let Some(dst) = cells.get_mut(ROWS_2.offset(i)..ROWS_2.offset(i) + src.len()) {
                dst.copy_from_slice(src);
            }
            // Block 0 (game) is read even when `rows[0] == 0`.
            if i == 0
                && src.is_empty()
                && let Some(dst) = cells.get_mut(0..b.width())
            {
                dst.fill(0);
            }
            at += n;
        }
    }
}

/// Metadata of a streamed corpus (everything in [`Corpus`] except `records`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CorpusMeta {
    /// Seats a game: the value head's length.
    pub seats: u8,
    /// The pot: the unit of shares, visits' priors and values.
    pub one: u64,
    /// Each file's digest (FNV-1a 64 over its bytes), in order.
    pub digests: Vec<u64>,
    /// The cache key ([`key`]).
    pub key: u64,
    /// Total records streamed.
    pub records: usize,
}

/// Streams `paths` one file at a time, calling `on_game(seats, one, records)`
/// for each game without materialising the whole corpus in memory.
pub fn stream_games<E>(
    paths: &[PathBuf],
    mut on_game: impl FnMut(u8, u64, &[Record]) -> Result<(), E>,
) -> Result<CorpusMeta, Result<Refusal, E>> {
    let mut seats = 0u8;
    let mut one = 0u64;
    let mut digests = Vec::with_capacity(paths.len());
    let mut records = 0usize;
    let mut game_buf = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        let bytes = std::fs::read(p).map_err(|e| {
            Ok(Refusal {
                path: p.clone(),
                why: Why::Io(e.to_string()),
            })
        })?;
        digests.push(fnv64(&bytes));
        let refuse = |why: Why| {
            Ok(Refusal {
                path: p.clone(),
                why,
            })
        };
        enum StreamErr<E> {
            Why(Why),
            User(E),
        }
        let (_, torn, _) = train::stream_games(
            &bytes,
            |h| {
                check_header(h).map_err(|e| StreamErr::Why(Why::Record(e)))?;
                if i == 0 {
                    (seats, one) = (h.seats, h.one);
                } else if h.seats != seats {
                    return Err(StreamErr::Why(Why::Mixed("seats")));
                } else if h.one != one {
                    return Err(StreamErr::Why(Why::Mixed("pot")));
                }
                Ok(())
            },
            |h, g| {
                game_buf.clear();
                game_buf.reserve(g.samples.len());
                for s in &g.samples {
                    game_buf.push(Record::new(s, &g.result, keyed(h)));
                }
                records += game_buf.len();
                on_game(h.seats, h.one, &game_buf).map_err(StreamErr::User)?;
                Ok(())
            },
        )
        .map_err(|e| match e {
            Ok(r) => refuse(Why::Record(r)),
            Err(StreamErr::Why(why)) => refuse(why),
            Err(StreamErr::User(u)) => Err(u),
        })?;
        if torn > 0 {
            return Err(refuse(Why::Torn(torn)));
        }
    }
    let key = key(&digests);
    Ok(CorpusMeta {
        seats,
        one,
        digests,
        key,
        records,
    })
}

/// Streams `paths` one file at a time, calling `on_record(seats, one, record)`
/// for each sample without materialising the whole corpus in memory.
pub fn stream<E>(
    paths: &[PathBuf],
    mut on_record: impl FnMut(u8, u64, Record) -> Result<(), E>,
) -> Result<CorpusMeta, Result<Refusal, E>> {
    stream_games(paths, |seats, one, recs| {
        for r in recs {
            on_record(seats, one, r.clone())?;
        }
        Ok(())
    })
}

/// A corpus read: its identity and every record, in file, game and sample
/// order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Corpus {
    /// Seats a game: the value head's length.
    pub seats: u8,
    /// The pot: the unit of shares, visits' priors and values.
    pub one: u64,
    /// Each file's digest (FNV-1a 64 over its bytes), in order.
    pub digests: Vec<u64>,
    /// The cache key ([`key`]).
    pub key: u64,
    /// Whether the records came from the cache.
    pub cached: bool,
    /// The records.
    pub records: Vec<Record>,
}

/// Why a corpus is refused, with the file it is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The file.
    pub path: PathBuf,
    /// Why.
    pub why: Why,
}

/// Why a file is refused, by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// It cannot be read.
    Io(String),
    /// `gx-log` refused it.
    Record(Refused),
    /// It ends in a frame cut short, this many bytes.
    Torn(usize),
    /// Its seats or pot differ from the first file's.
    Mixed(&'static str),
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "corpus {}: ", self.path.display())?;
        match &self.why {
            Why::Io(e) => write!(f, "{e}"),
            Why::Record(Refused::Encoder { record, ours }) => {
                write!(f, "recorded with encoder {record}, the net reads {ours}")
            }
            Why::Record(Refused::Hash { record, ours }) => write!(
                f,
                "encoder schema hash {record:#018x}, the net's is {ours:#018x}"
            ),
            Why::Record(r) => write!(f, "refused: {r:?}"),
            Why::Torn(n) => write!(f, "torn tail of {n} bytes (a run still writing?)"),
            Why::Mixed(what) => write!(f, "its {what} differs from the first file's"),
        }
    }
}

impl std::error::Error for Refusal {}

/// The cache key of files with `digests`, read through `rows/2`.
pub fn key(digests: &[u64]) -> u64 {
    let mut b = MAGIC.to_vec();
    b.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    b.extend_from_slice(ENCODER.as_bytes());
    b.extend_from_slice(&ROWS_2.hash().to_le_bytes());
    digests
        .iter()
        .for_each(|d| b.extend_from_slice(&d.to_le_bytes()));
    fnv64(&b)
}

/// Whether a file was recorded with `rows/4`.
pub(crate) fn keyed(h: &Header) -> bool {
    h.encoder == ROWS_4.name
}

/// Refuses a file of another encoder than `rows/2` or `rows/4`, which has
/// `rows/2`'s shape.
pub(crate) fn check_header(h: &Header) -> Result<(), Refused> {
    let (name, hash) = if keyed(h) {
        (ROWS_4.name, ROWS_4.hash())
    } else {
        (ENCODER, ROWS_2.hash())
    };
    h.check(name, hash, &widths())
}

/// The widths `Header::check` holds a file to: each state block's, then
/// the option block's.
fn widths() -> Vec<u16> {
    let b = ROWS_2.blocks.iter().chain([&ROWS_2.options]);
    b.map(|b| b.width() as u16).collect()
}

/// Reads one file's bytes into `c` (the first file sets its seats and
/// pot), or refuses it.
fn cold(bytes: &[u8], first: bool, c: &mut Corpus) -> Result<(), Why> {
    let r = train::read(bytes).map_err(Why::Record)?;
    check_header(&r.header).map_err(Why::Record)?;
    if r.torn > 0 {
        return Err(Why::Torn(r.torn));
    }
    if first {
        (c.seats, c.one) = (r.header.seats, r.header.one);
    } else if r.header.seats != c.seats {
        return Err(Why::Mixed("seats"));
    } else if r.header.one != c.one {
        return Err(Why::Mixed("pot"));
    }
    for g in &r.games {
        c.records.extend(
            g.samples
                .iter()
                .map(|s| Record::new(s, &g.result, keyed(&r.header))),
        );
    }
    Ok(())
}

/// Reads `paths` in order: from `cache` (a directory) when it holds this
/// corpus, else cold, then writes the cache there. `None` reads cold and
/// writes nothing.
pub fn load(paths: &[PathBuf], cache: Option<&Path>) -> Result<Corpus, Refusal> {
    let mut files = Vec::with_capacity(paths.len());
    for p in paths {
        let refuse = |e: std::io::Error| Refusal {
            path: p.clone(),
            why: Why::Io(e.to_string()),
        };
        files.push(std::fs::read(p).map_err(refuse)?);
    }
    let digests: Vec<u64> = files.iter().map(|b| fnv64(b)).collect();
    let key = key(&digests);
    let at = cache.map(|d| d.join(format!("{key:016x}.gxtc")));
    let hit = at.as_deref().and_then(|p| std::fs::read(p).ok());
    if let Some(c) = hit.and_then(|b| decode(&b, key, &digests)) {
        return Ok(c);
    }
    let mut c = Corpus {
        seats: 0,
        one: 0,
        digests: Vec::new(),
        key,
        cached: false,
        records: Vec::new(),
    };
    for (i, (p, b)) in paths.iter().zip(&files).enumerate() {
        cold(b, i == 0, &mut c).map_err(|why| Refusal {
            path: p.clone(),
            why,
        })?;
    }
    c.digests = digests;
    if let Some(p) = at {
        // A cache that cannot be written costs the next run its reading,
        // nothing else.
        let tmp = p.with_extension("gxtc.tmp");
        let wrote = p
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&tmp, encode(&c)))
            .and_then(|()| std::fs::rename(&tmp, &p));
        if let Err(e) = wrote {
            eprintln!("gx-train: cache {} not written: {e}", p.display());
        }
    }
    Ok(c)
}

fn put_u8s(b: &mut Vec<u8>, x: &[u8]) {
    b.extend_from_slice(&(x.len() as u32).to_le_bytes());
    b.extend_from_slice(x);
}

fn put_bools(b: &mut Vec<u8>, x: &[bool]) {
    b.extend_from_slice(&(x.len() as u32).to_le_bytes());
    b.extend(x.iter().map(|&v| u8::from(v)));
}

fn put_u16s(b: &mut Vec<u8>, x: &[u16]) {
    b.extend_from_slice(&(x.len() as u32).to_le_bytes());
    x.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
}

fn put_i32s(b: &mut Vec<u8>, x: &[i32]) {
    b.extend_from_slice(&(x.len() as u32).to_le_bytes());
    x.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
}

fn put_u32s(b: &mut Vec<u8>, x: &[u32]) {
    b.extend_from_slice(&(x.len() as u32).to_le_bytes());
    x.iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
}

fn put_64s(b: &mut Vec<u8>, x: impl ExactSizeIterator<Item = [u8; 8]>) {
    b.extend_from_slice(&(x.len() as u32).to_le_bytes());
    x.for_each(|v| b.extend_from_slice(&v));
}

/// The cache file's bytes of `c` (module doc).
pub fn encode(c: &Corpus) -> Vec<u8> {
    let mut b = MAGIC.to_vec();
    b.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    b.extend_from_slice(&c.key.to_le_bytes());
    b.push(c.seats);
    b.extend_from_slice(&c.one.to_le_bytes());
    put_64s(&mut b, c.digests.iter().map(|d| d.to_le_bytes()));
    b.extend_from_slice(&(c.records.len() as u32).to_le_bytes());
    for r in &c.records {
        b.extend_from_slice(&r.seed.to_le_bytes());
        b.extend_from_slice(&[r.rotation, r.seat, r.end as u8, u8::from(r.keyed)]);
        put_u16s(&mut b, &r.rows);
        put_i32s(&mut b, &r.cells);
        b.extend_from_slice(&r.n.to_le_bytes());
        put_i32s(&mut b, &r.options);
        put_u32s(&mut b, &r.visits);
        put_64s(&mut b, r.root.iter().map(|v| v.to_le_bytes()));
        put_64s(&mut b, r.shares.iter().map(|v| v.to_le_bytes()));
        b.extend_from_slice(&r.turn.to_le_bytes());
        b.extend_from_slice(&r.end_turn.to_le_bytes());
        put_u8s(&mut b, &r.place2);
        put_u32s(&mut b, &r.left);
        put_64s(&mut b, r.opt_q.iter().map(|v| v.to_le_bytes()));
        put_u32s(&mut b, &r.opt_prior);
        put_bools(&mut b, &r.cand);
    }
    let check = fnv64(&b);
    b.extend_from_slice(&check.to_le_bytes());
    b
}

/// A cursor over the cache's fixed-width fields.
struct Cur<'a>(&'a [u8]);

impl Cur<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (a, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*a)
    }

    fn len(&mut self, each: usize) -> Option<usize> {
        let n = u32::from_le_bytes(self.take()?) as usize;
        (n.checked_mul(each)? <= self.0.len()).then_some(n)
    }

    fn list<const N: usize, T>(&mut self, f: fn([u8; N]) -> T) -> Option<Vec<T>> {
        let n = self.len(N)?;
        (0..n).map(|_| self.take().map(f)).collect()
    }
}

fn decode_record(c: &mut Cur<'_>) -> Option<Record> {
    let seed = u64::from_le_bytes(c.take()?);
    let [rotation, seat, end, keyed] = c.take()?;
    let end = [End::Over, End::Capped, End::Stalled]
        .get(usize::from(end))
        .copied()?;
    Some(Record {
        seed,
        rotation,
        seat,
        end,
        keyed: keyed != 0,
        rows: c.list(u16::from_le_bytes)?,
        cells: c.list(i32::from_le_bytes)?,
        n: u16::from_le_bytes(c.take()?),
        options: c.list(i32::from_le_bytes)?,
        visits: c.list(u32::from_le_bytes)?,
        root: c.list(i64::from_le_bytes)?,
        shares: c.list(u64::from_le_bytes)?,
        turn: u32::from_le_bytes(c.take()?),
        end_turn: u32::from_le_bytes(c.take()?),
        place2: c.list(|b: [u8; 1]| b[0])?,
        left: c.list(u32::from_le_bytes)?,
        opt_q: c.list(i64::from_le_bytes)?,
        opt_prior: c.list(u32::from_le_bytes)?,
        cand: c.list(|b: [u8; 1]| b[0] != 0)?,
    })
}

/// The corpus a cache file holds, when it is whole and of `key` and
/// `digests`.
pub fn decode(b: &[u8], key: u64, digests: &[u64]) -> Option<Corpus> {
    let (body, check) = b.split_last_chunk::<8>()?;
    if fnv64(body) != u64::from_le_bytes(*check) {
        return None;
    }
    let mut c = Cur(body);
    let ok = c.take::<8>()? == *MAGIC
        && u16::from_le_bytes(c.take()?) == CACHE_VERSION
        && u64::from_le_bytes(c.take()?) == key;
    if !ok {
        return None;
    }
    let seats = c.take::<1>()?[0];
    let one = u64::from_le_bytes(c.take()?);
    if c.list(u64::from_le_bytes)? != digests {
        return None;
    }
    let n = c.len(1)?;
    let mut records = Vec::with_capacity(n);
    for _ in 0..n {
        records.push(decode_record(&mut c)?);
    }
    c.0.is_empty().then(|| Corpus {
        seats,
        one,
        digests: digests.to_vec(),
        key,
        cached: true,
        records,
    })
}
