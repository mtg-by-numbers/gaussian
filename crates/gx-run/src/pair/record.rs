//! `pair --record DIR`: every game of a run as one `gxgame/1` frame
//! (`gx_log::game`), and the replay that checks a record against the engine.
//!
//! Off unless `--record` asks: without it `pair` plays through
//! [`game::play`] exactly as before. With it each game is played through
//! [`game::play_on`] with a [`Tape`], which only reads the store, so the
//! games, the document (apart from its command line) and the summary are the
//! same; one line more says what was recorded.
//!
//! The state hash at a turn boundary is the canonical state blob's own hash
//! (`gx_blob`, 12-state-blob, F33): the store in slot order, without its
//! caches, journal marks or padding, hashed by FNV-1a 128 and cut to its low
//! 64 bits. `pair` runs no journal, so `gx-log`'s chain hash, a fold over
//! logged events, is not there to take.
//!
//! [`replay`] plays a recorded game again with `gx_policy::Replay` answering
//! every seat from the recorded choices, and names the first turn whose hash
//! differs. It refuses a record of another commit, card release or deck by
//! name ([`check`]).

use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gx_blob::StoreCodec;
use gx_blob::codec::HASHED_HEADER;
use gx_core::control::Decision;
use gx_log::game::{self as rec, End, Game, Header, Mark};
use gx_policy::Ctx as PolCtx;
use gx_policy::Replay;

use super::arm::{Arm, Pos};
use super::cost;
use super::game::{self, Played, St, Tables};
use super::stats;
use super::train::Trainer;

/// The card release a run plays: the pinned faces file's digest.
pub fn cards() -> &'static str {
    gx_front::ogram::FACES_SHA256
}

/// One digest per deck: FNV-1a 64 over its commander and its library ids.
pub fn decks(t: &Tables) -> Vec<u64> {
    (0..t.seats)
        .map(|s| {
            let ids = core::iter::once(t.commanders[s]).chain(t.decks[s].iter().copied());
            rec::fnv64(&ids.flat_map(u16::to_le_bytes).collect::<Vec<u8>>())
        })
        .collect()
}

/// The run's identity: `arms` are the listed arms' labels.
pub fn header(t: &Tables, commit: &str, arms: impl Into<Vec<String>>, cap: u64) -> Header {
    Header {
        commit: commit.to_owned(),
        cards: cards().to_owned(),
        source: match &t.source {
            game::Source::Fixed => "fixed".to_owned(),
            game::Source::Lists(stems) => stems.join(","),
        },
        decks: decks(t),
        arms: arms.into(),
        cap,
    }
}

/// The state hash of `g`; 0 if the blob does not encode.
pub fn state_hash(g: &St, buf: &mut [u8]) -> u64 {
    match g.encode(buf) {
        Ok(_) => buf
            .get(HASHED_HEADER..HASHED_HEADER + 8)
            .and_then(|b| b.try_into().ok())
            .map_or(0, u64::from_le_bytes),
        Err(_) => 0,
    }
}

/// What a game leaves on the record while it plays.
pub struct Tape {
    buf: Vec<u8>,
    choices: Vec<u16>,
    marks: Vec<Mark>,
    turn: u32,
    hash: u64,
}

impl Default for Tape {
    fn default() -> Self {
        Tape {
            buf: vec![0; St::MAX_BYTES],
            choices: Vec::new(),
            marks: Vec::new(),
            turn: 0,
            hash: 0,
        }
    }
}

impl Tape {
    /// A mark when `g` is in a turn the last mark was not (always at 0).
    pub fn after(&mut self, g: &St, at: u64) {
        let turn = g.turn_plan.turn_no;
        if at == 0 || turn != self.turn {
            self.turn = turn;
            let hash = state_hash(g, &mut self.buf);
            self.marks.push(Mark { at, turn, hash });
        }
    }

    /// The choice index of the next decision.
    pub fn choice(&mut self, i: u16) {
        self.choices.push(i);
    }

    /// The game's end state.
    pub fn end(&mut self, g: &St) {
        self.turn = g.turn_plan.turn_no;
        self.hash = state_hash(g, &mut self.buf);
    }

    /// The game's frame.
    pub(crate) fn game(
        self,
        seats: usize,
        seed: u64,
        rotation: usize,
        r: &Result<Played, String>,
    ) -> Game {
        let (end, winners, left, place2, stall) = match r {
            Ok(p) => (
                if p.over { End::Over } else { End::Capped },
                p.winners,
                p.left,
                stats::places(p)[..p.seats]
                    .iter()
                    .map(|&x| (x * 2.0).round() as u8)
                    .collect(),
                String::new(),
            ),
            Err(e) => (End::Stalled, 0, 0, vec![0; seats], e.clone()),
        };
        Game {
            seed,
            rotation: rotation as u8,
            end,
            winners,
            left,
            place2,
            turn: self.turn,
            stall,
            choices: self.choices,
            marks: self.marks,
            hash: self.hash,
        }
    }
}

/// A run's record file, written a frame per game.
pub struct Writer {
    /// `None` for a buffered writer: its frames wait in `held`.
    file: Option<File>,
    held: Vec<u8>,
    path: PathBuf,
    games: u64,
    bytes: u64,
    err: Option<String>,
}

impl Writer {
    /// Creates `path` (and its directory) and writes the header.
    pub fn create(path: &Path, h: &Header) -> Result<Writer, String> {
        let at = |e: std::io::Error| format!("--record {}: {e}", path.display());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(at)?;
        }
        let mut file = File::create(path).map_err(at)?;
        let mut b = Vec::new();
        rec::header(h, &mut b);
        file.write_all(&b).map_err(at)?;
        Ok(Writer {
            file: Some(file),
            held: Vec::new(),
            path: path.to_owned(),
            games: 0,
            bytes: b.len() as u64,
            err: None,
        })
    }

    /// A writer that keeps its frames in memory, for one seed of a parallel
    /// run; [`Writer::merge`] appends them to the run's file.
    pub fn buffered_like(&self) -> Writer {
        Writer {
            file: None,
            held: Vec::new(),
            path: self.path.clone(),
            games: 0,
            bytes: 0,
            err: None,
        }
    }

    /// Appends the frames `other` (a [`Writer::buffered_like`]) holds.
    pub fn merge(&mut self, other: Writer) {
        if let Some(e) = other.err {
            self.err.get_or_insert(e);
            return;
        }
        self.put(&other.held, other.games);
    }

    fn write(&mut self, g: &Game) {
        let mut b = Vec::new();
        rec::frame(g, &mut b);
        self.put(&b, 1);
    }

    fn put(&mut self, b: &[u8], games: u64) {
        let Some(file) = self.file.as_mut() else {
            self.held.extend_from_slice(b);
            self.games += games;
            return;
        };
        match file.write_all(b) {
            Ok(()) => {
                self.games += games;
                self.bytes += b.len() as u64;
            }
            Err(e) => {
                let why = format!("--record {}: {e}", self.path.display());
                self.err.get_or_insert(why);
            }
        }
    }

    /// The summary line, or the first write error.
    pub fn finish(self) -> Result<String, String> {
        if let Some(e) = self.err {
            return Err(e);
        }
        Ok(format!(
            "pair: recorded {} games, {} bytes ({} a game) -> {}",
            self.games,
            self.bytes,
            self.bytes.checked_div(self.games).unwrap_or(0),
            self.path.display()
        ))
    }
}

/// What a run records: `--record`'s game file and `--train-record`'s
/// training file, each `None` without its flag.
#[derive(Default)]
pub struct Sinks {
    pub game: Option<Writer>,
    pub train: Option<Trainer>,
}

impl Sinks {
    /// In-memory sinks for one seed of a parallel run, one for each of
    /// `self`'s.
    pub fn buffered_like(&self) -> Sinks {
        Sinks {
            game: self.game.as_ref().map(Writer::buffered_like),
            train: self.train.as_ref().map(Trainer::buffered_like),
        }
    }

    /// Appends what `other` (a [`Sinks::buffered_like`]) took.
    pub fn merge(&mut self, other: Sinks) {
        if let (Some(w), Some(o)) = (self.game.as_mut(), other.game) {
            w.merge(o);
        }
        if let (Some(t), Some(o)) = (self.train.as_mut(), other.train) {
            t.merge(o);
        }
    }

    /// The game record `w` alone.
    pub fn game(w: Writer) -> Sinks {
        Sinks {
            game: Some(w),
            train: None,
        }
    }

    /// Each file's summary line, the game record's first, or the first write
    /// error.
    pub fn finish(self) -> Result<Vec<String>, String> {
        let mut lines = Vec::new();
        if let Some(w) = self.game {
            lines.push(w.finish()?);
        }
        if let Some(tr) = self.train {
            lines.push(tr.finish()?);
        }
        Ok(lines)
    }
}

/// [`game::play`], and with `s`'s writers the game's frame on each record.
pub fn play(
    t: &Tables,
    seed: u64,
    rotation: usize,
    arms: &mut [Box<dyn Arm + '_>],
    cap: u64,
    s: &mut Sinks,
) -> Result<Played, String> {
    play_rotated(t, seed, rotation, 0, arms, cap, s)
}

/// [`play`] with `t`'s decks cyclically rotated by `deck_shift` across seats.
pub fn play_rotated(
    t: &Tables,
    seed: u64,
    rotation: usize,
    deck_shift: usize,
    arms: &mut [Box<dyn Arm + '_>],
    cap: u64,
    s: &mut Sinks,
) -> Result<Played, String> {
    super::live::rotation(rotation);
    if s.game.is_none() && s.train.is_none() {
        let r = game::play_rotated(t, seed, deck_shift, arms, cap, None, None);
        cost::done(seed, rotation);
        return r;
    }
    let mut tape = s.game.is_some().then(Tape::default);
    if let Some(tr) = s.train.as_mut() {
        tr.start(seed, rotation);
    }
    let r = game::play_rotated(
        t,
        seed,
        deck_shift,
        arms,
        cap,
        tape.as_mut(),
        s.train.as_mut(),
    );
    cost::done(seed, rotation);
    if let (Some(w), Some(tape)) = (s.game.as_mut(), tape) {
        w.write(&tape.game(t.seats, seed, rotation, &r));
    }
    r
}

/// One recorded answer stream, shared by the four seats.
struct Replayed<'a>(Rc<RefCell<Replay<'a>>>);

impl Arm for Replayed<'_> {
    fn name(&self) -> &str {
        gx_policy::replay::INFO.name
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        gx_policy::Policy::reset(&mut *self.0.borrow_mut(), seed, seat);
    }
    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        pos.ask(&mut *self.0.borrow_mut(), false, dec, codes, cx)
    }
}

/// Refuses a record `h` that `t` at `commit` cannot replay, by name.
pub fn check(h: &Header, t: &Tables, commit: &str) -> Result<(), rec::Refused> {
    h.check(commit, cards(), &decks(t))
}

/// The deck shift used when `g` was recorded: `0` unless `h` is an
/// identical-arm pod whose recorded opening hash matches `deck_shift` rather
/// than `0`.
pub(crate) fn replay_shift(t: &Tables, h: &Header, g: &Game) -> usize {
    if h.arms.len() != t.seats || !h.arms.iter().all(|a| *a == h.arms[0]) {
        return 0;
    }
    let cand = super::seats::deck_shift(g.seed, usize::from(g.rotation), t.seats);
    if cand == 0 {
        return 0;
    }
    let Some(want) = g.marks.first().map(|m| m.hash) else {
        return 0;
    };
    let mut buf = vec![0u8; St::MAX_BYTES];
    let mut start_hash = |shift: usize| {
        game::Live::begin_rotated(t, g.seed, shift)
            .ok()
            .map(|live| state_hash(&live.g, &mut buf))
    };
    if start_hash(0) != Some(want) && start_hash(cand) == Some(want) {
        cand
    } else {
        0
    }
}

/// Plays `g` again from its choices and compares it with the record: every
/// turn hash, the end hash and the end. `Err` names the first difference.
pub fn replay(t: &Tables, h: &Header, g: &Game) -> Result<(), String> {
    let shift = replay_shift(t, h, g);
    let r = Rc::new(RefCell::new(Replay::new(&g.choices)));
    let mut arms: Vec<Box<dyn Arm + '_>> = (0..t.seats)
        .map(|_| Box::new(Replayed(Rc::clone(&r))) as Box<dyn Arm + '_>)
        .collect();
    let mut tape = Tape::default();
    let got = game::play_rotated(t, g.seed, shift, &mut arms, h.cap, Some(&mut tape), None);
    let again = tape.game(t.seats, g.seed, usize::from(g.rotation), &got);
    let (used, out) = (r.borrow().used(), r.borrow().ran_out());
    agree(g, &again, used, out)
}

/// Compares a game played again, `again`, with its record `g`: every turn
/// hash, the end hash and the end; `used` of the recorded choices were
/// answered, and `out` says the game asked for one more. `Err` names the
/// first difference.
pub(crate) fn agree(g: &Game, again: &Game, used: usize, out: bool) -> Result<(), String> {
    let who = format!("seed {} rotation {}", g.seed, g.rotation);
    let k = g.marks.iter().zip(&again.marks).take_while(|(a, b)| a == b);
    let k = k.count();
    if k < g.marks.len().max(again.marks.len()) {
        let (want, have) = (g.marks.get(k), again.marks.get(k));
        let turn = want.or(have).map_or(0, |m| m.turn);
        return Err(format!(
            "{who}: turn {turn} differs first (boundary {k}): recorded {want:?}, replayed {have:?}"
        ));
    }
    if again.hash != g.hash || again.end != g.end || used != g.choices.len() || out {
        return Err(format!(
            "{who}: the end differs: recorded {:?} hash {:#x}, replayed {:?} hash {:#x}, \
             {used} of {} choices used",
            g.end,
            g.hash,
            again.end,
            again.hash,
            g.choices.len()
        ));
    }
    Ok(())
}
