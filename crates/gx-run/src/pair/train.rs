//! `pair --train-record DIR`: the recorded seat's searched decisions as one
//! `gxtrain/1` file (`gx_log::train`), beside `--record`'s `gxgame/1` file.
//!
//! Design: the nets design page's G5 (the training sidecar) and its G5b row.
//!
//! Off unless `--train-record` asks: without it no arm's search is read and
//! `pair` plays, scores and prints exactly as before. With it the games are
//! the same games (the sampler only reads the store, into buffers of its own);
//! one line more says what was recorded.
//!
//! **The recorded seat** is the arm listed first: the candidate, or `W` of
//! `--seats W,X,Y,Z`. In rotation `r` it sits at seat `r` in both forms. Its
//! label is the header's. A sample is written at each of that seat's
//! decisions where its tree searched (`Outcome::searched`: two or more root
//! candidates); with `--train-all-seats`, every seat that searched is
//! recorded. An arm that searches no tree writes frames with no samples.
//!
//! **What a sample holds.** The answering seat's own [`SeatView`] through a
//! seat encoder (`rows/2` unless `--train-encoder NAME`), nothing else: the
//! hidden-information fence is the encoder trait's. Option rows are the legal
//! list's, in code order, so a candidate's option is the code it plays first
//! (`Outcome::root_codes`; a plan or macro variant shares its code). Each root
//! candidate is kept, one not yet visited with 0 visits. `choice` is the
//! search's (`Outcome::choice`), which a payment plan then plays source by
//! source.
//!
//! **Units: shares of the pot**, `one` = 65 536 (`gx_search::sim::leaf::POT`).
//! A candidate's prior is `Outcome::root_prior` when non-zero, falling back to
//! the uniform `POT / n` over its `n` candidates when uniform-prior search
//! leaves it 0. Q is
//! `Outcome::root_q`. The root value per seat is the mean of the leaf vectors
//! backed up through the root: `root_value / visits`, rounded toward zero,
//! the visits summed over the root's edges (0 when nothing was scored). The
//! end's shares are the leaf's own split (CR 104.2a, 104.4a): `POT / k` to
//! each of the `k` seats with a share, 0 to a seat that left.
//!
//! A decision the encoder refuses (a block past its bound) or whose option
//! rows are not one per code is not written and is counted.
//!
//! When the search seat moves out of `pair` (C11's `SearchSeat`), the hook
//! [`Trainer::asked`] and `Arm::take_root` move with it: the seat hands its
//! `Outcome` and position to the sampler instead of the play loop asking.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use gx_core::control::Decision;
use gx_encode::encoder::{Out, SeatEncoder};
use gx_encode::registry::{Entry, Registry};
use gx_encode::schema::{Block, Schema};
use gx_encode::view::{Board, Pending, SeatView};
use gx_log::game::End;
use gx_log::train::{self as rec, Cand, Ending, Header, Shape};
use gx_search::sim::leaf::POT;
use gx_search::tree::Outcome;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use super::arm::Arm;
use super::game::{Dv, N, Played, St, Tables};
use super::stats;

/// The encoder a training record reads unless `--train-encoder` names one.
pub const ENCODER: &str = "rows/2";

/// A block's shape as the header names it.
fn shape(b: &Block) -> Shape {
    Shape {
        name: b.name.to_owned(),
        width: b.width() as u16,
        max: b.rows.max() as u16,
    }
}

/// The header of a record read with `s`.
pub fn header(s: &Schema, commit: &str, label: &str, record: u64) -> Header {
    Header {
        commit: commit.to_owned(),
        cards: super::record::cards().to_owned(),
        label: label.to_owned(),
        record,
        encoder: s.name.to_owned(),
        hash: s.hash(),
        seats: N as u8,
        one: POT as u64,
        blocks: s.blocks.iter().map(shape).collect(),
        options: shape(&s.options),
    }
}

/// The seat encoder `name` of `reg`, or why not.
fn seat_encoder<'r>(reg: &'r Registry, name: &str) -> Result<&'r dyn SeatEncoder, String> {
    match reg.lookup(name) {
        Some(Entry::Seat(e)) => Ok(&**e),
        Some(Entry::Hidden(_)) => Err(format!(
            "--train-encoder {name}: reads hidden information, never a seat's input"
        )),
        None => Err(format!("--train-encoder {name}: no such encoder")),
    }
}

/// Where a [`Trainer`] writes completed game frames: directly to a file or
/// into an in-memory buffer for parallel seed workers (`pair --jobs`).
enum Sink {
    File(File),
    Buf(Vec<u8>),
}

impl Sink {
    fn write_all(&mut self, data: &[u8]) -> std::io::Result<()> {
        match self {
            Sink::File(f) => f.write_all(data),
            Sink::Buf(b) => {
                b.extend_from_slice(data);
                Ok(())
            }
        }
    }
}

/// A run's training record, written a frame per game.
pub struct Trainer {
    reg: Registry,
    name: String,
    h: Header,
    w: rec::Writer,
    sink: Sink,
    path: PathBuf,
    /// The seat recorded this game.
    seat: u8,
    /// Record searched decisions from every seat, not only `seat`.
    all_seats: bool,
    /// Minimum simulations (`Outcome::sims`) required to record root policy
    /// targets (`cands`). Faster searches still record state and value targets
    /// with an empty candidate list (KataGo playout-cap policy gating).
    pol_min_sims: u32,
    /// The turn each seat was seen gone at; 0 while in.
    left: [u32; N],
    cells: Vec<i32>,
    rows: Vec<u16>,
    options: Vec<i32>,
    dv: Box<Dv>,
    x: Box<Scratch>,
    games: u64,
    samples: u64,
    /// Searched decisions not written: refused by the encoder or the writer.
    unfit: u64,
    /// Recorded samples whose policy targets were gated (`o.sims < pol_min_sims`).
    pol_gated: u64,
    /// Root decisions skipped because `land_first` played a land unsearched.
    lands_first_skipped: u64,
    bytes: u64,
    err: Option<String>,
}

impl Trainer {
    /// Creates `path` (and its directory) and writes the header for the
    /// encoder `name`, the recorded arm `label` and the paired `gxgame/1`
    /// header's digest `record`.
    pub fn create(
        path: &Path,
        name: &str,
        commit: &str,
        label: &str,
        record: u64,
    ) -> Result<Trainer, String> {
        let reg = Registry::builtin();
        let s = *seat_encoder(&reg, name)?.schema();
        let h = header(&s, commit, label, record);
        let at = |e: std::io::Error| format!("--train-record {}: {e}", path.display());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(at)?;
        }
        let mut file = File::create(path).map_err(at)?;
        let mut b = Vec::new();
        rec::header(&h, &mut b);
        file.write_all(&b).map_err(at)?;
        Ok(Trainer {
            name: name.to_owned(),
            h,
            w: rec::Writer::default(),
            sink: Sink::File(file),
            path: path.to_owned(),
            seat: 0,
            all_seats: false,
            pol_min_sims: 0,
            left: [0; N],
            cells: vec![0; s.cells()],
            rows: vec![0; s.blocks.len()],
            options: Vec::new(),
            dv: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            games: 0,
            samples: 0,
            unfit: 0,
            pol_gated: 0,
            lands_first_skipped: 0,
            bytes: b.len() as u64,
            err: None,
            reg,
        })
    }

    /// Records searched decisions from every seat when `all` is true.
    pub fn with_all_seats(mut self, all: bool) -> Self {
        self.all_seats = all;
        self
    }

    /// Gates root policy targets (`cands`) on searches with `o.sims >= min_sims`.
    /// Decisions with fewer simulations still record state, options, and root
    /// value targets, with an empty `cands` list (`0` = no gating).
    pub fn with_pol_min_sims(mut self, min_sims: u32) -> Self {
        self.pol_min_sims = min_sims;
        self
    }

    /// Creates an in-memory buffered worker [`Trainer`] with the same schema,
    /// header and seat settings as `self`, for parallel seed execution.
    pub fn buffered_like(&self) -> Trainer {
        let reg = Registry::builtin();
        let s = *seat_encoder(&reg, &self.name)
            .expect("validated encoder")
            .schema();
        Trainer {
            name: self.name.clone(),
            h: self.h.clone(),
            w: rec::Writer::default(),
            sink: Sink::Buf(Vec::new()),
            path: self.path.clone(),
            seat: 0,
            all_seats: self.all_seats,
            pol_min_sims: self.pol_min_sims,
            left: [0; N],
            cells: vec![0; s.cells()],
            rows: vec![0; s.blocks.len()],
            options: Vec::new(),
            dv: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            games: 0,
            samples: 0,
            unfit: 0,
            pol_gated: 0,
            lands_first_skipped: 0,
            bytes: 0,
            err: None,
            reg,
        }
    }

    /// Appends a buffered worker [`Trainer`]'s frames and counters into `self`.
    pub fn merge(&mut self, other: Trainer) {
        if let Some(e) = other.err {
            self.err.get_or_insert(e);
            return;
        }
        if let Sink::Buf(buf) = other.sink
            && let Err(e) = self.sink.write_all(&buf)
        {
            let why = format!("--train-record {}: {e}", self.path.display());
            self.err.get_or_insert(why);
            return;
        }
        self.games += other.games;
        self.samples += other.samples;
        self.unfit += other.unfit;
        self.pol_gated += other.pol_gated;
        self.lands_first_skipped += other.lands_first_skipped;
        self.bytes += other.bytes;
    }

    /// Starts a game in rotation `rotation`: the listed-first arm's seat.
    pub fn start(&mut self, rotation: usize) {
        self.seat = rotation as u8;
        self.left = [0; N];
        *self.dv = Dv::ZERO;
    }

    /// Notes the seats `g` shows gone, at its turn.
    fn seen(&mut self, g: &St) {
        let left = g.header.seat_fields[super::game::LEFT];
        for (s, t) in self.left.iter_mut().enumerate() {
            if left & (1 << s) != 0 && *t == 0 {
                *t = g.turn_plan.turn_no.max(1);
            }
        }
    }

    /// After `arm` answered `dec` over `codes` at `g` (nothing applied yet,
    /// `at` decisions before it): the sample, when the recorded seat searched.
    pub fn asked(
        &mut self,
        t: &Tables,
        g: &mut St,
        dec: &Decision,
        codes: &[u32],
        at: u64,
        arm: &mut dyn Arm,
    ) {
        self.seen(g);
        if !self.all_seats && dec.answerer != self.seat {
            return;
        }
        let Some(o) = arm.take_root() else {
            return;
        };
        if !o.searched {
            if o.lands_first > 0 {
                self.lands_first_skipped += 1;
            }
            return;
        }
        match self.sample(t, g, dec, codes, at, &o) {
            Ok(()) => self.samples += 1,
            Err(()) => self.unfit += 1,
        }
    }

    /// Encodes and writes one searched decision.
    fn sample(
        &mut self,
        t: &Tables,
        g: &mut St,
        dec: &Decision,
        codes: &[u32],
        at: u64,
        o: &Outcome,
    ) -> Result<(), ()> {
        let program: &dyn Program = &t.book;
        let ok = gx_view::chars::pull(&*g, &mut *self.dv, &program, &mut *self.x).is_ok();
        let chars = ok.then(|| self.dv.view());
        let turn = g.turn_plan.turn_no;
        let v = SeatView::new(Board::new(g, chars), dec.answerer);
        let p = Pending::of(dec, codes)
            .with_names(program.choosable_names())
            .with_name_count(program.name_count());
        let e = seat_encoder(&self.reg, &self.name).map_err(|_| ())?;
        let s = e.schema();
        let mut out = Out {
            cells: &mut self.cells,
            rows: &mut self.rows,
        };
        e.encode(&v, &mut out).map_err(|_| ())?;
        self.options.resize(s.option_cells(codes.len() + 1), 0);
        let k = e
            .encode_options(&v, &p, &mut self.options)
            .map_err(|_| ())?;
        if k != codes.len() {
            return Err(());
        }
        let n = usize::from(o.root_n);
        let visits: i64 = (0..n).map(|i| i64::from(o.root_visits[i])).sum();
        let value: Vec<i64> = o.root_value.iter().map(|v| v / visits.max(1)).collect();
        let record_pol = o.sims >= self.pol_min_sims;
        let cands: Vec<Cand> = if record_pol {
            let uniform = (POT / n.max(1) as i64) as u32;
            (0..n)
                .map(|i| Cand {
                    option: o.root_codes[i],
                    visits: o.root_visits[i],
                    prior: if o.root_prior[i] != 0 {
                        o.root_prior[i]
                    } else {
                        uniform
                    },
                    q: o.root_q[i],
                })
                .collect()
        } else {
            self.pol_gated += 1;
            Vec::new()
        };
        let d = rec::Decision {
            at,
            turn,
            seat: dec.answerer,
            choice: o.choice,
            rows: &self.rows,
            cells: &self.cells,
            options: &self.options[..s.option_cells(k)],
            cands: &cands,
            value: &value,
        };
        self.w.sample(&self.h, &d).map_err(|_| ())
    }

    /// The game's frame: seed `seed`, the result `r`, the store at the end.
    pub fn end(&mut self, seed: u64, r: &Result<Played, String>, g: &St) {
        self.seen(g);
        let (end, place2, shares) = match r {
            Ok(p) => {
                let share = stats::shares(p);
                let k = share.iter().filter(|&&s| s > 0.0).count() as u64;
                let pot = (POT as u64).checked_div(k).unwrap_or(0);
                (
                    if p.over { End::Over } else { End::Capped },
                    stats::places(p).map(|x| (x * 2.0).round() as u8).to_vec(),
                    share.map(|s| if s > 0.0 { pot } else { 0 }).to_vec(),
                )
            }
            Err(_) => (End::Stalled, vec![0; N], vec![0; N]),
        };
        let e = Ending {
            seed,
            rotation: self.seat,
            end,
            turn: g.turn_plan.turn_no,
            place2,
            shares,
            left: self.left.to_vec(),
        };
        let mut b = Vec::new();
        let wrote = self
            .w
            .finish(&self.h, &e, &mut b)
            .map_err(|why| format!("{why:?}"))
            .and_then(|()| self.sink.write_all(&b).map_err(|e| e.to_string()));
        match wrote {
            Ok(()) => {
                self.games += 1;
                self.bytes += b.len() as u64;
            }
            Err(e) => {
                let why = format!("--train-record {}: {e}", self.path.display());
                self.err.get_or_insert(why);
            }
        }
    }

    /// The summary line, or the first write error.
    pub fn finish(self) -> Result<String, String> {
        if let Some(e) = self.err {
            return Err(e);
        }
        let warn = if self.lands_first_skipped > 0 {
            format!(
                " [WARNING: {} root land-play decisions skipped by land_first — corpus lacks PlayLand supervision]",
                self.lands_first_skipped
            )
        } else {
            String::new()
        };
        let gated = if self.pol_gated > 0 {
            format!(", {} policy-gated", self.pol_gated)
        } else {
            String::new()
        };
        Ok(format!(
            "pair: train-recorded {} games, {} samples ({} searched decisions not written{}), \
             {} bytes ({} a sample) with {} -> {}{}",
            self.games,
            self.samples,
            self.unfit,
            gated,
            self.bytes,
            self.bytes.checked_div(self.samples).unwrap_or(0),
            self.name,
            self.path.display(),
            warn
        ))
    }
}
