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
//! hidden-information fence is the encoder trait's. The view carries the run's card facts
//! (`rows/4` writes their stable card keys). Option rows are the legal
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
//! **A search that saw the cards** (`clair-` arms, `pair/clair_arm.rs`) records
//! the same samples: the answering seat's own view, never a hidden card (an
//! encoder that reads one stays refused). The header says how it saw them
//! (`gxtrain/1.2`, `gx_log::train::header_sighted`): `masked`, `hands` or `peek`.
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
use gx_log::train::{self as rec, Ending, Header, Shape};
use gx_search::sim::leaf::POT;
use gx_search::tree::Outcome;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

mod pool;
mod targets;

use pool::{GamePool, Saved, Slot};

use super::arm::Arm;
use super::game::{Dv, N, Played, St, Tables};
use super::stats;

/// One answered decision handed to [`Trainer::asked`].
pub struct Asked<'a> {
    pub dec: &'a Decision,
    pub codes: &'a [u32],
    pub at: u64,
    pub choice: u16,
}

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
pub fn header(s: &Schema, commit: &str, label: &str, record: u64, seats: u8) -> Header {
    Header {
        commit: commit.to_owned(),
        cards: super::record::cards().to_owned(),
        label: label.to_owned(),
        record,
        encoder: s.name.to_owned(),
        hash: s.hash(),
        seats,
        one: POT as u64,
        blocks: s.blocks.iter().map(shape).collect(),
        options: shape(&s.options),
    }
}

/// Whether the recorded arm's settings label sets `cand_random` (it names a
/// key only at a value other than its default, `gx_search::seat::keys`).
fn marks_random(label: &str) -> bool {
    label
        .split([';', '[', ']'])
        .any(|p| p == "cand_random=true")
}

/// How the recorded arm's search saw the cards: `masked`, `hands` or `peek`
/// when `label` is a `clair-` arm (its sight token ends the label, after any
/// `[...]` block), else `None`.
fn sight_of(label: &str) -> Option<&'static str> {
    let rest = label.strip_prefix("clair-")?;
    let tail = rest.rsplit_once(']').map_or(rest, |(_, t)| t);
    tail.split('-')
        .find_map(|t| ["masked", "hands", "peek"].into_iter().find(|s| *s == t))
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
    /// Samples carry the random candidate's mark (`gxtrain/1.1`): the recorded arm sets `cand_random`.
    marks: bool,
    sink: Sink,
    path: PathBuf,
    /// The seat recorded this game.
    seat: u8,
    /// Record searched decisions from every seat, not only `seat`.
    all_seats: bool,
    /// Record every live seat's view of each sampled position (`--train-all-views`).
    all_views: bool,
    /// Record capped games with all-zero outcome shares (`--train-capped-no-winner`).
    capped_no_winner: bool,
    /// Minimum simulations (`Outcome::sims`) required to record root policy
    /// targets (`cands`). Faster searches still record state and value targets
    /// with an empty candidate list (KataGo playout-cap policy gating).
    pol_min_sims: u32,
    /// Per-game root/leaf sampling reservoirs (active when capped or recording leaves).
    pool: GamePool,
    /// The turn each seat was seen gone at; 0 while in.
    left: [u32; N],
    cells: Vec<i32>,
    rows: Vec<u16>,
    options: Vec<i32>,
    dv: Box<Dv>,
    x: Box<Scratch>,
    games: u64,
    samples: u64,
    /// Mid-game leaf positions written (`--train-record-leaves`).
    leaf_samples: u64,
    /// Non-acting live seat views written (`--train-all-views`).
    alt_views: u64,
    /// Capped games and their samples recorded with no-winner shares.
    no_winner_games: u64,
    no_winner_samples: u64,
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
    /// header's digest `record`, for games of `seats` seats (2 to [`N`]):
    /// every value, share, place and left vector holds `seats` entries.
    pub fn create(
        path: &Path,
        name: &str,
        commit: &str,
        label: &str,
        record: u64,
        seats: usize,
    ) -> Result<Trainer, String> {
        let reg = Registry::builtin();
        let s = *seat_encoder(&reg, name)?.schema();
        let h = header(&s, commit, label, record, seats as u8);
        let at = |e: std::io::Error| format!("--train-record {}: {e}", path.display());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(at)?;
        }
        let mut file = File::create(path).map_err(at)?;
        let mut b = Vec::new();
        let sight = sight_of(label);
        let marks = sight.is_some() || marks_random(label);
        if let Some(sight) = sight {
            rec::header_sighted(&h, sight, &mut b);
        } else if marks {
            rec::header_marked(&h, &mut b);
        } else {
            rec::header(&h, &mut b);
        }
        file.write_all(&b).map_err(at)?;
        let mut t = Self::empty(
            reg,
            name.to_owned(),
            h,
            Sink::File(file),
            path.to_owned(),
            &s,
            marks,
        );
        t.bytes = b.len() as u64;
        Ok(t)
    }

    fn empty(
        reg: Registry,
        name: String,
        h: Header,
        sink: Sink,
        path: PathBuf,
        s: &Schema,
        marks: bool,
    ) -> Trainer {
        Trainer {
            name,
            h,
            w: if marks {
                rec::Writer::marking()
            } else {
                rec::Writer::default()
            },
            marks,
            sink,
            path,
            seat: 0,
            all_seats: false,
            all_views: false,
            capped_no_winner: false,
            pol_min_sims: 0,
            pool: GamePool::new(None, 0),
            left: [0; N],
            cells: vec![0; s.cells()],
            rows: vec![0; s.blocks.len()],
            options: Vec::new(),
            dv: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            games: 0,
            samples: 0,
            leaf_samples: 0,
            alt_views: 0,
            no_winner_games: 0,
            no_winner_samples: 0,
            unfit: 0,
            pol_gated: 0,
            lands_first_skipped: 0,
            bytes: 0,
            err: None,
            reg,
        }
    }

    /// Records searched decisions from every seat when `all` is true.
    pub fn with_all_seats(mut self, all: bool) -> Self {
        self.all_seats = all;
        self
    }

    /// Records every live seat's view of each sampled position when `all` is true.
    pub fn with_all_views(mut self, all: bool) -> Self {
        self.all_views = all;
        self
    }

    /// Records capped games with an explicit no-winner outcome (all shares 0) when `on` is true.
    pub fn with_capped_no_winner(mut self, on: bool) -> Self {
        self.capped_no_winner = on;
        self
    }

    /// Gates root policy targets (`cands`) on searches with `o.sims >= min_sims`.
    /// Decisions with fewer simulations still record state, options, and root
    /// value targets, with an empty `cands` list (`0` = no gating).
    pub fn with_pol_min_sims(mut self, min_sims: u32) -> Self {
        self.pol_min_sims = min_sims;
        self
    }

    /// Records `leaves` mid-game leaf positions per recorded seat per game,
    /// sampled uniformly over the game with a deterministic per-game seed.
    pub fn with_record_leaves(mut self, leaves: u32) -> Self {
        self.pool = GamePool::new(self.pool.root_cap(), leaves);
        self
    }

    /// Caps root samples at `cap` per recorded seat per game (`None` = uncapped),
    /// sampled uniformly over the game with a deterministic per-game seed.
    pub fn with_samples_per_seat(mut self, cap: Option<u32>) -> Self {
        self.pool = GamePool::new(cap, self.pool.leaf_cap());
        self
    }

    /// Creates an in-memory buffered worker [`Trainer`] with the same schema,
    /// header and seat settings as `self`, for parallel seed execution.
    pub fn buffered_like(&self) -> Trainer {
        let reg = Registry::builtin();
        let s = *seat_encoder(&reg, &self.name)
            .expect("validated encoder")
            .schema();
        let mut tr = Self::empty(
            reg,
            self.name.clone(),
            self.h.clone(),
            Sink::Buf(Vec::new()),
            self.path.clone(),
            &s,
            self.marks,
        );
        tr.all_seats = self.all_seats;
        tr.all_views = self.all_views;
        tr.capped_no_winner = self.capped_no_winner;
        tr.pol_min_sims = self.pol_min_sims;
        tr.pool = GamePool::new(self.pool.root_cap(), self.pool.leaf_cap());
        tr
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
        self.leaf_samples += other.leaf_samples;
        self.alt_views += other.alt_views;
        self.no_winner_games += other.no_winner_games;
        self.no_winner_samples += other.no_winner_samples;
        self.unfit += other.unfit;
        self.pol_gated += other.pol_gated;
        self.lands_first_skipped += other.lands_first_skipped;
        self.bytes += other.bytes;
    }

    /// Starts a game of `seed` in `rotation`: the listed-first arm's seat.
    pub fn start(&mut self, seed: u64, rotation: usize) {
        self.seat = rotation as u8;
        self.left = [0; N];
        *self.dv = Dv::ZERO;
        self.pool.reset(seed, self.seat);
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

    /// After `arm` answered `asked` at `g` (nothing applied yet): records a
    /// searched root decision or samples an unsearched mid-game leaf position.
    pub fn asked(&mut self, t: &Tables, g: &mut St, asked: Asked<'_>, arm: &mut dyn Arm) {
        self.seen(g);
        if !self.all_seats && asked.dec.answerer != self.seat {
            return;
        }
        let root = arm.take_root();
        if let Some(o) = root.filter(|o| o.searched) {
            self.record_root(t, g, &asked, &o);
            return;
        }
        if root.is_some_and(|o| o.lands_first > 0) {
            self.lands_first_skipped += 1;
        }
        if self.pool.leaf_cap() > 0 && g.turn_plan.turn_no >= 1 {
            self.record_leaf(t, g, &asked);
        }
    }

    fn record_root(&mut self, t: &Tables, g: &mut St, asked: &Asked<'_>, o: &Outcome) {
        if !self.pool.buffered() {
            let chars_ok = self.pull_chars(t, g);
            let (viewers, nv) = self.viewers(g, asked.dec.answerer);
            for &viewer in &viewers[..nv] {
                match self.stream_root(t, g, asked, o, chars_ok, viewer) {
                    Ok(()) => self.samples += 1,
                    Err(()) => self.unfit += 1,
                }
            }
            return;
        }
        let seat = usize::from(asked.dec.answerer);
        let slot = self.pool.pick_root(seat);
        if slot == Slot::Skip {
            return;
        }
        match self.make_saved_views(t, g, asked, Some(o)) {
            Ok(saved) => self.pool.put_root(seat, slot, saved),
            Err(()) => self.unfit += 1,
        }
    }

    fn record_leaf(&mut self, t: &Tables, g: &mut St, asked: &Asked<'_>) {
        let seat = usize::from(asked.dec.answerer);
        let slot = self.pool.pick_leaf(seat);
        if slot == Slot::Skip {
            return;
        }
        match self.make_saved_views(t, g, asked, None) {
            Ok(saved) => self.pool.put_leaf(seat, slot, saved),
            Err(()) => self.unfit += 1,
        }
    }

    /// Seats whose views are recorded at `g` for a decision answered by `answerer`:
    /// `[answerer]` by default, or every live seat in `0..self.h.seats` in ascending
    /// seat order when `--train-all-views` is set.
    fn viewers(&self, g: &St, answerer: u8) -> ([u8; N], usize) {
        let mut out = [0u8; N];
        if !self.all_views {
            out[0] = answerer;
            return (out, 1);
        }
        let left = g.header.seat_fields[super::game::LEFT];
        let mut n = 0;
        for s in 0..self.h.seats {
            if left & (1 << s) == 0 {
                out[n] = s;
                n += 1;
            }
        }
        (out, n)
    }

    fn pull_chars(&mut self, t: &Tables, g: &St) -> bool {
        let program: &dyn Program = &t.book;
        gx_view::chars::pull(g, &mut *self.dv, &program, &mut *self.x).is_ok()
    }

    /// Encodes `viewer`'s legal [`SeatView`] (plus legal options when `acting` is `Some`),
    /// returning `(option_count, option_cells)`.
    fn encode_view(
        &mut self,
        t: &Tables,
        g: &mut St,
        chars_ok: bool,
        viewer: u8,
        acting: Option<&Asked<'_>>,
    ) -> Result<(usize, usize), ()> {
        let chars = chars_ok.then(|| self.dv.view());
        let v = SeatView::new(Board::new(g, chars), viewer).with_facts(&t.facts);
        let e = seat_encoder(&self.reg, &self.name).map_err(|_| ())?;
        let s = e.schema();
        let mut out = Out {
            cells: &mut self.cells,
            rows: &mut self.rows,
        };
        e.encode(&v, &mut out).map_err(|_| ())?;
        let Some(asked) = acting else {
            return Ok((0, 0));
        };
        let program: &dyn Program = &t.book;
        let p = Pending::of(asked.dec, asked.codes)
            .with_names(program.choosable_names())
            .with_name_count(program.name_count());
        self.options
            .resize(s.option_cells(asked.codes.len() + 1), 0);
        let k = e
            .encode_options(&v, &p, &mut self.options)
            .map_err(|_| ())?;
        if k != asked.codes.len() || k > usize::from(self.h.options.max) {
            return Err(());
        }
        Ok((k, s.option_cells(k)))
    }

    /// Encodes and writes one root view (unbuffered mode).
    fn stream_root(
        &mut self,
        t: &Tables,
        g: &mut St,
        asked: &Asked<'_>,
        o: &Outcome,
        chars_ok: bool,
        viewer: u8,
    ) -> Result<(), ()> {
        let acting = viewer == asked.dec.answerer;
        let (_, opt_cells) = self.encode_view(t, g, chars_ok, viewer, acting.then_some(asked))?;
        let (choice, cands, value, gated) = self.view_targets(acting, asked, Some(o));
        let random = self.random_of(acting, Some(o), &cands);
        let d = rec::Decision {
            at: asked.at,
            turn: g.turn_plan.turn_no,
            seat: viewer,
            choice,
            rows: &self.rows,
            cells: &self.cells,
            options: &self.options[..opt_cells],
            cands: &cands,
            value: &value,
        };
        self.w.sample_marked(&self.h, &d, random).map_err(|_| ())?;
        self.alt_views += u64::from(!acting);
        if gated {
            self.pol_gated += 1;
        }
        Ok(())
    }

    /// Encodes one root (`root = Some`) or leaf (`root = None`) view into a
    /// compact buffered sample.
    fn make_saved(
        &mut self,
        t: &Tables,
        g: &mut St,
        asked: &Asked<'_>,
        root: Option<&Outcome>,
        chars_ok: bool,
        viewer: u8,
    ) -> Result<Saved, ()> {
        let acting = viewer == asked.dec.answerer;
        let (k, opt_cells) = self.encode_view(t, g, chars_ok, viewer, acting.then_some(asked))?;
        let (choice, cands, value, pol_gated) = self.view_targets(acting, asked, root);
        let random = self.random_of(acting, root, &cands);
        if acting && (usize::from(choice) >= k || cands.iter().any(|c| usize::from(c.option) >= k))
        {
            return Err(());
        }
        Ok(Saved {
            at: asked.at,
            turn: g.turn_plan.turn_no,
            seat: viewer,
            choice,
            rows: self.rows.clone(),
            cells: pool::pack_cells(&self.h, &self.rows, &self.cells),
            options: self.options[..opt_cells].to_vec(),
            cands,
            value,
            random,
            is_leaf: root.is_none(),
            is_alt_view: !acting,
            pol_gated,
        })
    }

    fn make_saved_views(
        &mut self,
        t: &Tables,
        g: &mut St,
        asked: &Asked<'_>,
        root: Option<&Outcome>,
    ) -> Result<Vec<Saved>, ()> {
        let chars_ok = self.pull_chars(t, g);
        let (viewers, nv) = self.viewers(g, asked.dec.answerer);
        let mut out = Vec::with_capacity(nv);
        let mut alt_unfit = 0u64;
        for &viewer in &viewers[..nv] {
            match self.make_saved(t, g, asked, root, chars_ok, viewer) {
                Ok(s) => out.push(s),
                Err(()) if viewer == asked.dec.answerer => return Err(()),
                Err(()) => alt_unfit += 1,
            }
        }
        self.unfit += alt_unfit;
        Ok(out)
    }

    /// Writes every buffered sample of the current game in ascending `at` order.
    fn flush_pool(&mut self) {
        for s in self.pool.drain_sorted() {
            pool::unpack_cells(&self.h, &s.rows, &s.cells, &mut self.cells);
            let d = rec::Decision {
                at: s.at,
                turn: s.turn,
                seat: s.seat,
                choice: s.choice,
                rows: &s.rows,
                cells: &self.cells,
                options: &s.options,
                cands: &s.cands,
                value: &s.value,
            };
            match self.w.sample_marked(&self.h, &d, s.random) {
                Ok(()) => {
                    self.samples += 1;
                    self.leaf_samples += u64::from(s.is_leaf);
                    self.alt_views += u64::from(s.is_alt_view);
                    self.pol_gated += u64::from(s.pol_gated);
                }
                Err(_) => self.unfit += 1,
            }
        }
    }

    /// The game's frame: seed `seed`, the result `r`, the store at the end.
    pub fn end(&mut self, seed: u64, r: &Result<Played, String>, g: &St) {
        self.seen(g);
        if self.pool.buffered() {
            self.flush_pool();
        }
        let game_samples = self.w.samples();
        let (end, place2, shares, no_winner) = match r {
            Ok(p) => {
                let place2 = stats::places(p).map(|x| (x * 2.0).round() as u8).to_vec();
                let nw = !p.over && self.capped_no_winner;
                let shares = if nw {
                    vec![0; N]
                } else {
                    let share = stats::shares(p);
                    let k = share.iter().filter(|&&s| s > 0.0).count() as u64;
                    let pot = (POT as u64).checked_div(k).unwrap_or(0);
                    share.map(|s| if s > 0.0 { pot } else { 0 }).to_vec()
                };
                let end = if p.over { End::Over } else { End::Capped };
                (end, place2, shares, nw)
            }
            Err(_) => (End::Stalled, vec![0; N], vec![0; N], false),
        };
        let seats = usize::from(self.h.seats);
        let (mut place2, mut shares, mut left) = (place2, shares, self.left.to_vec());
        place2.truncate(seats);
        shares.truncate(seats);
        left.truncate(seats);
        let e = Ending {
            seed,
            rotation: self.seat,
            end,
            turn: g.turn_plan.turn_no,
            place2,
            shares,
            left,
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
                if no_winner {
                    self.no_winner_games += 1;
                    self.no_winner_samples += game_samples;
                }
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
        let tag = |n: u64, what: &str| {
            if n > 0 {
                format!(", {n} {what}")
            } else {
                String::new()
            }
        };
        let pct = 100.0 * self.no_winner_samples as f64 / self.samples.max(1) as f64;
        let no_win = match self.no_winner_games {
            0 => String::new(),
            g => format!(
                ", {} no-winner ({g} capped, {pct:.1}%)",
                self.no_winner_samples
            ),
        };
        Ok(format!(
            "pair: train-recorded {} games, {} samples ({} searched decisions not written{}{}{}{}), 
             {} bytes ({} a sample) with {} -> {}{}",
            self.games,
            self.samples,
            self.unfit,
            tag(self.pol_gated, "policy-gated"),
            tag(self.leaf_samples, "leaves"),
            tag(self.alt_views, "alt-views"),
            no_win,
            self.bytes,
            self.bytes.checked_div(self.samples).unwrap_or(0),
            self.name,
            self.path.display(),
            warn
        ))
    }
}
