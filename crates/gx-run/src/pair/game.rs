//! One four-seat Commander game between four [`Arm`]s, and the decks every
//! game plays.
//!
//! The shape is `gx-policy`'s `tests/game/harness.rs`: `start`, the legal
//! list of a posed decision, `apply`, the turn. What this adds is the
//! harness's own bookkeeping: the decision count, whether the game ended or
//! hit the cap, the winners and the left mask, and the decision at which each
//! seat's `left` bit first appeared (the place's leave order).
//!
//! A stall — an `apply` error or a `Halt` — is returned as a reason, never as
//! a score.

use std::path::{Path, PathBuf};

use gx_bench::real::Missing;
use gx_bench::real::RealBook;
use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names::{self, Line, Resolved, Section};
use gx_bench::real_cmdr::stamp::Stamp;
use gx_bench::real_cmdr::standins::stand_in;
use gx_bench::real_cmdr::{self};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_encode::facts::{CardFacts, card_key};
use gx_encode::view::{Board, FullView};
use gx_policy::Ctx as PolCtx;
use gx_policy::seed::decision_seed;
use gx_prog::format::{FORMATS, FormatId};
use gx_state::journal::{FullLog, Journal, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::n4;
use gx_view::derive::Buffer;

use crate::pair::arm::{Arm, Pos};
use crate::pair::record::Tape;
use crate::pair::share;
use crate::pair::tally::{self, End};
use crate::pair::train::{Asked, Trainer};
use crate::pair::{cost, live as lv};

/// The store the four-seat layout is built for.
pub type St = n4::Store;
/// Its `derived` buffer.
pub type Dv = n4::Derived;
/// Seats of the four-seat layout.
pub const N: usize = n4::N;
/// The format row every game plays.
const FORMAT: u8 = FormatId::Commander as u8;
/// Where the header keeps the seats that left (CR 800.4a).
pub(crate) const LEFT: usize = core::mem::offset_of!(SeatHeader, left);
/// Where it keeps `GameOver`'s winners (CR 104.2).
const WINNERS: usize = core::mem::offset_of!(SeatHeader, winners);

/// Where a run's four deck lists came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// `gx-bench`'s fixed Commander decks, the ones the benches play.
    Fixed,
    /// Four `.ids.tsv` files under a directory, by file stem.
    Lists(Vec<String>),
}

/// The four decks a run plays and the program they are linked into.
pub struct Tables {
    /// The program: only the four decks' cards, ids dense from 1.
    pub book: RealBook,
    /// Each deck's library, commander not included.
    pub decks: [Vec<u16>; N],
    /// Each deck's commander.
    pub commanders: [u16; N],
    /// The game's seat count, 2 to [`N`] (`--game-seats`, issue #4180): seat
    /// `k < seats` plays deck `k`; the layout stays n4 and the rest are empty.
    pub seats: usize,
    /// Where the lists came from, for the output header.
    pub source: Source,
    /// What was stood in, for the output header (zeros when nothing was).
    pub standins: Stamp,
    /// The printed card facts of every card of `book`, built once per run
    /// (SRCH-WALK1) and borrowed by every seat of every game.
    pub facts: CardFacts,
    /// `--turns N`: a game still going past this turn counts as capped.
    pub max_turns: u32,
    /// `--count-allocs`: each apply runs armed, its allocations counted.
    pub count_allocs: bool,
}

/// The facts table of `book`, built once for the run, with each card's
/// stable key (`rows/4`): `ids[i]` is card `i + 1`'s Oracle id.
pub(super) fn facts_of<S: AsRef<str>>(book: &RealBook, ids: &[S]) -> Result<CardFacts, String> {
    let cards = u16::try_from(book.len()).unwrap_or(u16::MAX);
    let keys: Vec<i32> = ids.iter().map(|id| card_key(id.as_ref())).collect();
    let f = CardFacts::build(book, cards).with_keys(&keys)?;
    Ok(f)
}

/// The Oracle ids of the program `link::link` makes of `lists`, by card id
/// (index = id - 1): the distinct cards its lines name, in Oracle-id order.
pub(super) fn oracle_ids<'a>(pool: &'a Pool, lists: &'a [List]) -> Vec<&'a str> {
    let mut ids: Vec<&str> = lists
        .iter()
        .flat_map(|l| l.main.iter().map(|(c, _)| c).chain(&l.commanders))
        .filter_map(|line| pool.resolve(line))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// What a played game left behind, in the form the scoring reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Played {
    /// Decisions answered and applied.
    pub decisions: u64,
    /// The game reached its end (CR 104.1) rather than the cap.
    pub over: bool,
    /// The game was still posing decisions at the cap.
    pub capped: bool,
    /// `GameOver`'s winners mask; 0 on a draw (CR 104.4a).
    pub winners: u8,
    /// The seats that left (CR 800.4a).
    pub left: u8,
    /// The decision count after the apply that first showed each seat's
    /// `left` bit; `None` for a seat still in the game.
    pub left_at: [Option<u64>; N],
    /// The game's seat count ([`Tables::seats`]).
    pub seats: usize,
}

pub(super) fn missing(m: &Missing) -> String {
    match m {
        Missing::Absent => format!(
            "the pinned card release is absent: {}",
            gx_front::ogram::ABSENT
        ),
        Missing::Broken(e) => format!("the pinned card release cannot be read: {e}"),
    }
}

/// The four Commander decks `gx-bench`'s benches play.
pub fn fixed() -> Result<Tables, String> {
    let c = real_cmdr::load_fixed().map_err(|m| missing(&m))?;
    Ok(Tables {
        facts: facts_of(&c.book, &c.oracle_ids)?,
        book: c.book,
        decks: c.decks,
        commanders: c.commanders,
        seats: N,
        source: Source::Fixed,
        standins: Stamp::none(N),
        max_turns: u32::MAX,
        count_allocs: false,
    })
}

impl Tables {
    /// These tables played at `seats` seats (2 to [`N`]): the first `seats`
    /// decks, in seat order.
    pub fn with_seats(mut self, seats: usize) -> Result<Tables, String> {
        if !(2..=self.seats).contains(&seats) {
            return Err(format!(
                "--game-seats {seats}: 2 to {} seats (the decks loaded)",
                self.seats
            ));
        }
        self.seats = seats;
        if self.standins.digest == 0 {
            self.standins.per_deck.truncate(seats);
            self.standins.commander.truncate(seats);
        }
        Ok(self)
    }

    /// These tables played to turn `turns` (`None`: no turn cap), the engine's
    /// allocations in each apply counted when `allocs`.
    pub fn with_counts(mut self, turns: Option<u32>, allocs: bool) -> Tables {
        self.max_turns = turns.unwrap_or(u32::MAX);
        self.count_allocs = allocs;
        self
    }
}

/// The four `.ids.tsv` deck lists under `dir`, linked into one program the
/// way `gx-bench`'s M1 verdict links them: with `decks`, the four named
/// stems in that order (seat 0 first); without it, every list in `dir`,
/// sorted by file name, which must be four.
///
/// With `standins`, a card that does not compile is replaced by a stand-in
/// from the pool before the link, as the `play` runner's `standins = true`
/// does (`gx_bench::real_cmdr::standins`); a card with no stand-in is still a
/// refusal. Without it the lists link as written or not at all.
pub fn lists(dir: &Path, decks: Option<&[String]>, standins: bool) -> Result<Tables, String> {
    lists_for(dir, decks, decks.map_or(N, <[String]>::len), standins)
}

/// [`lists`] at `seats` seats (2 to [`N`]): without `decks`, `dir` must hold
/// `seats` `.ids.tsv` files; with `decks`, `decks` names the `seats` stems.
pub fn lists_for(
    dir: &Path,
    decks: Option<&[String]>,
    seats: usize,
    standins: bool,
) -> Result<Tables, String> {
    let found = match decks {
        Some(stems) => named(dir, stems)?,
        None => every(dir, seats)?,
    };
    link_found(found, standins)
}

/// Every `.ids.tsv` list under `dir`, sorted by file name; `seats` of them.
fn every(dir: &Path, seats: usize) -> Result<Vec<(String, PathBuf)>, String> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".ids.tsv") else {
            continue;
        };
        found.push((stem.to_owned(), path));
    }
    found.sort();
    if found.len() != seats {
        let word = if seats == N {
            "four".into()
        } else {
            seats.to_string()
        };
        return Err(format!(
            "{}: {seats} `.ids.tsv` deck lists are needed, found {}; name {word} with --decks",
            dir.display(),
            found.len()
        ));
    }
    Ok(found)
}

/// The lists `decks` names under `dir`, in the order named.
fn named(dir: &Path, stems: &[String]) -> Result<Vec<(String, PathBuf)>, String> {
    if !(2..=N).contains(&stems.len()) {
        return Err(format!(
            "--decks: 2 to {N} deck stems are needed, found {}",
            stems.len()
        ));
    }
    let mut found: Vec<(String, PathBuf)> = Vec::with_capacity(stems.len());
    for stem in stems {
        if found.iter().any(|(s, _)| s == stem) {
            return Err(format!("--decks: {stem} is named twice"));
        }
        let path = dir.join(format!("{stem}.ids.tsv"));
        if !path.is_file() {
            return Err(format!("--decks: {} is not a file", path.display()));
        }
        found.push((stem.clone(), path));
    }
    Ok(found)
}

/// `--decks A,B,...`: 2 to `N` deck stems, in seat order.
pub fn parse_decks(text: &str) -> Result<Vec<String>, String> {
    let stems: Vec<String> = text.split(',').map(|s| s.trim().to_owned()).collect();
    if !(2..=N).contains(&stems.len()) || stems.iter().any(String::is_empty) {
        return Err(format!(
            "--decks {text}: 2 to {N} comma-separated stems expected"
        ));
    }
    Ok(stems)
}

/// One deck pass over `found` (stem, path), then the link.
fn link_found(found: Vec<(String, PathBuf)>, standins: bool) -> Result<Tables, String> {
    share::with_pool(|pool| link_in(pool, found, standins))
}

/// [`link_found`] over a loaded `pool`. The stand-in stock lowers the whole
/// release, so it is loaded only when a line of a list cannot be linked as it
/// is; lists that need none give the tables `standins = false` gives (a deck
/// with no stand-in stamps as one not stood in).
pub(crate) fn link_in(
    pool: &Pool,
    found: Vec<(String, PathBuf)>,
    standins: bool,
) -> Result<Tables, String> {
    let mut texts = Vec::with_capacity(found.len());
    for (_, path) in &found {
        texts.push(std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?);
    }
    let mut owned = None;
    let stock = if standins && texts.iter().any(|t| needs_stand_in(pool, t)) {
        Some(share::stock(pool, &mut owned)?)
    } else {
        None
    };
    let mut deck_lists = Vec::with_capacity(N);
    let mut stood_all = Vec::with_capacity(N);
    for ((stem, _), text) in found.iter().zip(&texts) {
        deck_lists.push(match &stock {
            None => {
                stood_all.push(None);
                list_from_tsv(text)
            }
            Some(stock) => {
                let stood = stand_in(&resolved(text), pool, stock);
                if !stood.complete() {
                    return Err(format!(
                        "deck {stem}: {} card(s) have no stand-in",
                        stood.failures.len()
                    ));
                }
                let list = names::list_of(&stood.lines);
                stood_all.push(Some(stood));
                list
            }
        });
    }
    let linked = link::link(pool, &deck_lists).map_err(|r| refused(&r))?;
    let seats = found.len();
    if linked.decks.len() != seats {
        return Err(format!(
            "{} decks linked, {seats} needed",
            linked.decks.len()
        ));
    }
    let format = &FORMATS[FormatId::Commander as usize];
    for (k, _) in found.iter().enumerate() {
        let c: &[u16] = linked.commanders.get(k).map_or(&[], Vec::as_slice);
        if c.len() != 1 {
            return Err(format!(
                "deck {k}: one commander is needed, found {}",
                c.len()
            ));
        }
        if let Err(e) = linked.check(k, format) {
            return Err(format!("deck {k}: {e:?}"));
        }
    }
    // Past `seats` the arrays repeat the last deck; no seat plays them.
    let decks: [Vec<u16>; N] = core::array::from_fn(|k| linked.decks[k.min(seats - 1)].clone());
    let commanders: [u16; N] = core::array::from_fn(|k| linked.commanders[k.min(seats - 1)][0]);
    Ok(Tables {
        facts: facts_of(&linked.book, &oracle_ids(pool, &deck_lists))?,
        book: linked.book,
        decks,
        commanders,
        seats,
        source: Source::Lists(found.into_iter().map(|(stem, _)| stem).collect()),
        standins: Stamp::of(&stood_all.iter().map(Option::as_ref).collect::<Vec<_>>()),
        max_turns: u32::MAX,
        count_allocs: false,
    })
}

/// Whether a line of the `.ids.tsv` text cannot be linked as it is (the test
/// `stand_in` replaces on); lowers only the cards the list names.
fn needs_stand_in(pool: &Pool, text: &str) -> bool {
    names::ids_tsv(text)
        .iter()
        .any(|(_, id, _)| !pool.reasons(id).is_empty())
}

/// A `.ids.tsv` file's lines as resolved lines, the form a stand-in pass
/// reads: every line already carries its Oracle id.
pub(super) fn resolved(text: &str) -> Vec<Resolved> {
    names::ids_tsv(text)
        .into_iter()
        .enumerate()
        .map(|(row, (count, id, section))| Resolved {
            line: Line {
                count,
                name: String::new(),
                section,
                at: row as u32 + 1,
            },
            oracle: Some(id),
            by_name: false,
            disagree: false,
            nearest: Vec::new(),
        })
        .collect()
}

/// A deck list from a `.ids.tsv` file: `count`, Oracle id, `commander` or not.
pub(super) fn list_from_tsv(text: &str) -> List {
    let mut list = List::default();
    for (count, id, section) in names::ids_tsv(text) {
        match section {
            Section::Commander => {
                let copies = count.min(link::MAX_DECK + 1) as usize;
                list.commanders.extend(core::iter::repeat_n(id, copies));
            }
            Section::Main => list.main.push((id, count)),
        }
    }
    list
}

/// The link refusal: how many cards, how many reasons, the eight that block
/// the most. Never a card name.
pub(super) fn refused(r: &link::Refused) -> String {
    let mut reasons: Vec<(&String, &usize)> = r.by_reason.iter().collect();
    reasons.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let top: Vec<String> = reasons
        .iter()
        .take(8)
        .map(|(k, n)| format!("{k}={n}"))
        .collect();
    format!(
        "link refused: {} cards blocked by {} reasons; most: {}",
        r.cards.len(),
        r.by_reason.len(),
        top.join(" ")
    )
}

/// Starts `seed`'s game over `t`'s decks shifted by `deck_shift` (seat `i`
/// gets deck `(i + n - shift) % n`) and steps it to its first decision.
fn start(
    t: &Tables,
    deck_shift: usize,
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    program: &dyn gx_view::ce::part::Program,
) -> Result<Decision, String> {
    let n = t.seats;
    let shift = deck_shift % n;
    let at = |i: usize| if i < n { (i + n - shift) % n } else { i };
    let decks: [&[u16]; N] = core::array::from_fn(|i| t.decks[at(i)].as_slice());
    let cmds: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&t.commanders[at(i)]));
    let setup = Setup {
        decks: &decks[..n],
        life: commander::starting_life(FORMAT, n).unwrap_or(40),
        format: FORMAT,
    };
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    commander::start_with(&mut cx, &setup, &cmds[..n], Options { autopay: true })
        .map_err(|e| format!("start refused: {e:?}"))?;
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    match step::<NoJournal, (), St, StoreRng>(&mut *g, &mut *d, &mut (), &mut env) {
        Ok(Outcome::Decision(dec)) => Ok(dec),
        Ok(other) => Err(format!("no first decision: {other:?}")),
        Err(e) => Err(format!("first step refused: {e:?}")),
    }
}

/// Records the `left` bit of every seat that newly showed it, at this many
/// decisions applied.
fn note_left(g: &St, decisions: u64, at: &mut [Option<u64>; N]) {
    let mask = g.header.seat_fields[LEFT];
    for (s, slot) in at.iter_mut().enumerate() {
        if mask & (1 << s) != 0 && slot.is_none() {
            *slot = Some(decisions);
        }
    }
}

/// A game in progress: the store, its buffers, the posed decision and the
/// harness's bookkeeping. [`play`] steps one to its end; [`Live::fork`] copies
/// one, so a caller can try an answer on the copy and leave the game as it
/// was (the leaf screen's edges and playouts, LEAF-2).
pub struct Live {
    /// The store.
    pub g: Box<St>,
    /// Its `derived` buffer.
    pub d: Box<Dv>,
    x: Box<Scratch>,
    /// The decision posed and not yet answered.
    pub dec: Decision,
    /// Each seat's decision ordinal.
    pub ordinal: [u32; N],
    left_at: [Option<u64>; N],
    /// Decisions answered and applied.
    pub decisions: u64,
    /// The game reached its end (CR 104.1).
    pub over: bool,
    /// The game's seat count ([`Tables::seats`]).
    pub seats: usize,
}

impl Live {
    /// `seed`'s game over `t`'s decks, stepped to its first decision.
    pub fn begin(t: &Tables, seed: u64) -> Result<Live, String> {
        Self::begin_rotated(t, seed, 0)
    }

    /// `seed`'s game over `t`'s decks rotated by `deck_shift` (deck `d` sits at
    /// seat `(d + deck_shift) % N`), stepped to its first decision.
    pub fn begin_rotated(t: &Tables, seed: u64, deck_shift: usize) -> Result<Live, String> {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let dec = start(t, deck_shift, &mut g, &mut d, &mut x, &t.book)?;
        Ok(Live {
            g,
            d,
            x,
            dec,
            ordinal: [0; N],
            left_at: [None; N],
            decisions: 0,
            over: false,
            seats: t.seats,
        })
    }

    /// A copy of the game at this decision, with a fresh `Scratch` (the legal
    /// list is listed again from the copied store). `pair` itself never forks.
    #[allow(dead_code)]
    pub fn fork(&self) -> Live {
        Live {
            g: Box::new(*self.g),
            d: Box::new(*self.d),
            x: Box::new(Scratch::ZERO),
            dec: self.dec,
            ordinal: self.ordinal,
            left_at: self.left_at,
            decisions: self.decisions,
            over: self.over,
            seats: self.seats,
        }
    }

    /// The posed decision's legal list.
    pub fn codes(&mut self, t: &Tables) -> Vec<u32> {
        super::list::codes(&mut self.x, &mut self.g, &mut self.d, &t.book, &self.dec)
    }

    /// Runs `f` over the clairvoyant view (every hand and library listed) of
    /// the posed decision, with the derived `chars` pulled when they can be.
    /// Reads the store only; `inspect` prints from it.
    pub fn with_view<R>(
        &mut self,
        t: &Tables,
        f: impl for<'a> FnOnce(&FullView<'a>, &Decision) -> R,
    ) -> R {
        let dec = self.dec;
        let pulled = gx_view::chars::pull(&*self.g, &mut *self.d, &t.book, &mut *self.x).is_ok();
        let chars = pulled.then(|| self.d.view());
        let v = FullView::new(Board::new(&mut *self.g, chars), dec.answerer);
        f(&v, &dec)
    }

    /// Asks `arm` for the posed decision over `codes`; nothing is applied.
    pub fn ask(&mut self, t: &Tables, seed: u64, arm: &mut dyn Arm, codes: &[u32]) -> u16 {
        let seat = usize::from(self.dec.answerer);
        let cx = PolCtx {
            seed: decision_seed(seed, self.dec.answerer, u64::from(self.ordinal[seat])),
            seat: self.dec.answerer,
            ordinal: self.ordinal[seat],
            turn: self.g.turn_plan.turn_no,
        };
        let mut pos = Pos {
            g: &mut self.g,
            d: &mut self.d,
            x: &mut self.x,
            program: &t.book,
            facts: Some(&t.facts),
        };
        arm.answer(&mut pos, &self.dec, codes, &cx)
    }

    /// Answers the posed decision with index `i`: `Ok(true)` while the game
    /// goes on, `Ok(false)` at its end. `Err` is a stall, with its reason.
    pub fn apply(&mut self, t: &Tables, i: u16) -> Result<bool, String> {
        self.apply_with::<NoJournal, ()>(t, i, &mut ())
    }

    /// [`Live::apply`] under journal mode `J` with event log `log`: the
    /// census (`pair::census`) replays a game under `Full` to see its events.
    pub fn apply_with<J: Journal, L: FullLog>(
        &mut self,
        t: &Tables,
        i: u16,
        log: &mut L,
    ) -> Result<bool, String> {
        let seat = usize::from(self.dec.answerer);
        self.ordinal[seat] = self.ordinal[seat].saturating_add(1);
        self.decisions += 1;
        let decisions = self.decisions;
        let mut src = StoreRng;
        let program: &dyn gx_view::ce::part::Program = &t.book;
        let mut env = Env::new(&mut src, program, &mut *self.x);
        let armed = t.count_allocs.then(gx_alloc::check::arm);
        let o =
            apply::<J, L, St, StoreRng>(&mut self.g, &mut self.d, log, &mut env, self.dec.tag, i);
        tally::allocated(armed.map_or(0, gx_alloc::check::Armed::disarm));
        tally::stalled(env.stalls);
        let o = o.map_err(|e| super::stall::refusal(decisions, &e))?;
        note_left(&self.g, decisions, &mut self.left_at);
        match o {
            Outcome::Decision(next) => {
                self.dec = next;
                Ok(true)
            }
            Outcome::Over => {
                self.over = true;
                Ok(false)
            }
            Outcome::Halt(k) => Err(format!("halted at {k:?} after {decisions} decisions")),
        }
    }

    /// What the game left behind so far, in the form the scoring reads.
    pub fn played(&self) -> Played {
        Played {
            decisions: self.decisions,
            over: self.over,
            capped: !self.over,
            winners: self.g.header.seat_fields[WINNERS],
            left: self.g.header.seat_fields[LEFT],
            left_at: self.left_at,
            seats: self.seats,
        }
    }
}

/// Plays `seed`'s game to its end or to `cap` decisions, `arms` seated by
/// seat index. Each arm is reset for its own seat first.
///
/// `Err` is a stall: an `apply` error or a `Halt`, with its reason.
pub fn play(
    t: &Tables,
    seed: u64,
    arms: &mut [Box<dyn Arm + '_>],
    cap: u64,
) -> Result<Played, String> {
    play_on(t, seed, arms, cap, None, None)
}

/// [`play`], and with `tape` each choice, each turn boundary and the end
/// written down (`pair --record`), and with `train` the recorded seat's
/// searched decisions sampled (`pair --train-record`); both only read the
/// store.
pub fn play_on(
    t: &Tables,
    seed: u64,
    arms: &mut [Box<dyn Arm + '_>],
    cap: u64,
    tape: Option<&mut Tape>,
    train: Option<&mut Trainer>,
) -> Result<Played, String> {
    play_rotated(t, seed, 0, arms, cap, tape, train)
}

/// [`play_on`] with `t`'s decks cyclically rotated by `deck_shift` across seats
/// (deck `d` sits at seat `(d + deck_shift) % N`).
pub fn play_rotated(
    t: &Tables,
    seed: u64,
    deck_shift: usize,
    arms: &mut [Box<dyn Arm + '_>],
    cap: u64,
    mut tape: Option<&mut Tape>,
    mut train: Option<&mut Trainer>,
) -> Result<Played, String> {
    if arms.len() < t.seats {
        return Err(format!("game needs {} arms, got {}", t.seats, arms.len()));
    }
    for (s, a) in arms.iter_mut().take(t.seats).enumerate() {
        a.reset(seed, s as u8);
    }
    let mut live = Live::begin_rotated(t, seed, deck_shift)?;
    lv::begin(seed, cap);
    if let Some(tp) = tape.as_deref_mut() {
        tp.after(&live.g, 0);
    }
    let r = steps(
        t,
        seed,
        arms,
        cap,
        &mut live,
        tape.as_deref_mut(),
        train.as_deref_mut(),
    );
    if let Some(tp) = tape {
        tp.end(&live.g);
    }
    let r = r.map(|()| live.played());
    tally::done(match &r {
        Err(why) => super::stall::end(why),
        Ok(p) if p.over => End::Ended,
        Ok(_) if live.g.turn_plan.turn_no > t.max_turns => End::TurnCap,
        Ok(_) => End::DecisionCap,
    });
    lv::game_over(r.is_err(), r.as_ref().is_ok_and(|p| p.capped));
    if let Some(tr) = train {
        tr.end(seed, &r, &live.g);
    }
    r
}

/// [`play_on`]'s loop.
fn steps(
    t: &Tables,
    seed: u64,
    arms: &mut [Box<dyn Arm + '_>],
    cap: u64,
    live: &mut Live,
    mut tape: Option<&mut Tape>,
    mut train: Option<&mut Trainer>,
) -> Result<(), String> {
    let probe = lv::slot();
    let mut meter = cost::Meter::start();
    while live.decisions < cap && live.g.turn_plan.turn_no <= t.max_turns {
        let codes = meter.listing(live.decisions + 1, || live.codes(t));
        if codes.is_empty() {
            return Err(format!(
                "no legal answer at decision {} ({} posed)",
                live.decisions, live.dec.count
            ));
        }
        let seat = usize::from(live.dec.answerer);
        lv::posed(&probe, &live.dec, &live.g);
        let i = live.ask(t, seed, &mut *arms[seat], &codes);
        let answered = lv::answered(&probe, &live.dec);
        if let Some(tr) = train.as_deref_mut() {
            let asked = Asked {
                dec: &live.dec,
                codes: &codes,
                at: live.decisions,
                choice: i,
            };
            tr.asked(t, &mut live.g, asked, &mut *arms[seat]);
        }
        if let Some(tp) = tape.as_deref_mut() {
            tp.choice(i);
        }
        let dec = live.dec;
        let more = meter.applying(|| live.apply(t, i))?;
        lv::applied(&probe, &dec, answered);
        if let Some(tp) = tape.as_deref_mut() {
            tp.after(&live.g, live.decisions);
        }
        if !more {
            break;
        }
    }
    Ok(())
}
