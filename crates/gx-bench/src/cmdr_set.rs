//! `gx-bench::cmdr_set`: whole four-seat Commander games of pinned deck
//! lists, one table per mechanic profile (`cmdr_<table>@4`, report-only).
//!
//! A table is four deck lists of Oracle ids and its game numbers; game `n` is
//! seeded [`game_seed`]`(NUMBERED, n)` (`docs/seeding.md`). Setup links the
//! lists ([`link::link`] lowers only their cards) and plays each game once with
//! [`Hbot`] (the policy the search walks with, D26) and automatic payment,
//! keeping every answer. One measured unit then plays every game again from
//! reset to end with the kept answers: the engine's setup, step, legal list and
//! apply, and no policy. `work` is the unit's decisions, so one row gives
//! instructions per decision and decisions per game.
//!
//! [`Game::hash`] folds every list and answer of a game. Two builds with equal
//! hashes played the same game, so their counts compare cost; unequal hashes
//! mean a different game, and only the count per decision is worth reading.
//!
//! The lists are preconstructed decks. `cmdr_mix` plays four of them unedited; in
//! the others some cards that do not compile yet are replaced by stand-ins, so
//! their cost is not that of the printed deck.
//!
//! A list never changes in place: a new deck is a new table version.
//!
//! [`trace`] splits a game's cost by turn, engine and bot apart.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use core::fmt;

use gx_core::control::{Decision, Outcome, game};
use gx_encode::facts::CardFacts;
use gx_policy::seed::{NUMBERED, decision_seed, game_seed};
use gx_policy::{Attach, Ctx, Hbot, Policy as _, answer_with_facts};
use gx_prog::format::{FORMATS, FormatId};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;
use gx_view::ce::part::Program as _;
use gx_view::derive::Buffer;

use crate::real::{Missing, Real};
use crate::real_cmdr::SPELLS;
use crate::real_cmdr::link::{self, List, Pool};
use crate::real_cmdr::names::{self, Line, Resolved, Section, ids_tsv};
use crate::real_cmdr::standins::{Stock, stand_in};
use crate::suite::{Error, Run};
use crate::transition::n4::{Dv, N, Policy, RealWorld, St};

pub mod trace;
use trace::Spans;

/// Decisions after which a game is a loop, never a result.
pub const CAP: usize = 20_000;

/// One bench table: four pinned lists and the seeds one unit plays.
pub struct Table {
    /// The row's name.
    pub name: &'static str,
    /// Each seat's list, `count<TAB>Oracle id<TAB>section` lines.
    pub decks: [&'static str; N],
    /// The game numbers of one unit (each seeded by [`seed_of`]).
    pub seeds: &'static [u64],
}

/// One recorded game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// The game's number; its seed is [`seed_of`] of it.
    pub seed: u64,
    /// Every answer, in decision order.
    pub answers: Vec<u16>,
    /// The fold of every decision's kind, seat, list and answer.
    pub hash: u64,
    /// Turns begun.
    pub turns: u32,
    /// Capacity stalls.
    pub stalls: u32,
    /// The most permanents on the battlefield at one decision.
    pub permanents: usize,
    /// The most tokens on the battlefield at one decision.
    pub tokens: usize,
    /// The most objects on the stack at one decision.
    pub stack: usize,
}

/// The permanents, the tokens among them and the stack objects of `g`.
fn board(g: &mut St) -> [usize; 3] {
    let r = EmitStore::regions(g);
    let stack = zone::segment(r.order, r.zones, r.index, zone::stack(N)).len();
    let on = r.slots.iter().filter(|s| s.zone == zone::battlefield(N));
    let (mut permanents, mut tokens) = (0, 0);
    for s in on {
        permanents += 1;
        tokens += usize::from(s.status & zone::status::TOKEN != 0);
    }
    [permanents, tokens, stack]
}

/// What a seat's policy is told beside the position.
fn attach<'a>(world: &'a RealWorld, facts: &'a CardFacts) -> Attach<'a> {
    Attach {
        names: world.real.book.choosable_names(),
        facts: Some(facts),
    }
}

/// The four seats' policies and the copy of the position they read.
struct Asker {
    seed: u64,
    pols: [Hbot; N],
    ords: [u32; N],
    // The policy reads a copy, as the play runner's seats do: a view it
    // pulls must not leave the game's own caches warmer than a replay's.
    g: Box<St>,
    dv: Box<Dv>,
    x: Box<Scratch>,
}

/// The seed of game number `n`: [`game_seed`]`(NUMBERED, n)`, never `n`
/// itself, so consecutive numbers share no seat stream (#6238).
pub const fn seed_of(n: u64) -> u64 {
    game_seed(NUMBERED, n)
}

impl Asker {
    /// The seats of game number `n`.
    fn new(n: u64) -> Self {
        let seed = seed_of(n);
        Self {
            seed,
            pols: core::array::from_fn(|s| {
                let mut p = Hbot::new();
                p.reset(seed, s as u8);
                p
            }),
            ords: [0; N],
            g: Box::new(St::EMPTY),
            dv: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }

    /// Copies the position `world` is in: its [`board`]. The caller has listed the decision, so its views are fresh.
    #[inline(never)]
    fn view(&mut self, world: &RealWorld) -> Result<[usize; 3], Error> {
        let (g, dv) = world.position();
        (*self.g, *self.dv) = (*g, *dv);
        gx_view::chars::pull(&*self.g, &mut *self.dv, &world.real.book, &mut *self.x)
            .map_err(Error::of("cmdr_set: chars"))?;
        Ok(board(&mut self.g))
    }

    /// The answer of `d`'s seat to the position [`Self::view`] copied.
    fn answer(&mut self, d: &Decision, codes: &[u32], attach: Attach<'_>) -> u16 {
        let s = usize::from(d.answerer);
        let cx = Ctx {
            seed: decision_seed(self.seed, d.answerer, u64::from(self.ords[s])),
            seat: d.answerer,
            ordinal: self.ords[s],
            turn: self.g.turn_plan.turn_no,
        };
        self.ords[s] += 1;
        let view = Some(self.dv.view());
        answer_with_facts(&mut self.pols[s], &mut *self.g, view, d, codes, &cx, attach)
    }
}

impl fmt::Display for Game {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "game seed={} decisions={} turns={} permanents={} tokens={} stack={} stalls={} play={:016x}",
            self.seed,
            self.answers.len(),
            self.turns,
            self.permanents,
            self.tokens,
            self.stack,
            self.stalls,
            self.hash
        )
    }
}

/// A linked table: the world, its decks and the recorded games.
pub struct Fixture {
    world: RealWorld,
    libraries: [Vec<u16>; N],
    commanders: [[u16; 1]; N],
    facts: CardFacts,
    /// The recorded games, in seed order.
    pub games: Vec<Game>,
    codes: Box<[u32; 512]>,
}

/// One list at every seat: its mechanic fills the board.
const fn mirror(name: &'static str, list: &'static str) -> Table {
    Table {
        name,
        decks: [list; N],
        seeds: &[1, 2, 3],
    }
}

/// The set; `suite` names one row per table, in this order.
pub const TABLES: [Table; 2] = [
    Table {
        name: "cmdr_mix",
        decks: [
            include_str!("../tests/m1/001.ids.tsv"),
            include_str!("../tests/m1/002.ids.tsv"),
            include_str!("../tests/m1/004.ids.tsv"),
            include_str!("../tests/m1/005.ids.tsv"),
        ],
        seeds: &[1, 2, 3],
    },
    mirror("cmdr_tokens", include_str!("../tables/tokens.v1.ids.tsv")),
];

const OPTIONS: game::Options = game::Options { autopay: true };

fn fold(h: u64, x: u64) -> u64 {
    (h ^ x).wrapping_mul(0x0100_0000_01b3).rotate_left(23)
}

/// The list of one `ids.tsv` text.
pub fn list_of(text: &str) -> List {
    let mut l = List::default();
    for (n, id, section) in ids_tsv(text) {
        match section {
            Section::Commander => l.commanders.push(id),
            _ => l.main.push((id, n)),
        }
    }
    l
}

impl Fixture {
    /// Links `decks` and records one game per seed.
    pub fn new(pool: &Pool, decks: &[&str; N], seeds: &[u64]) -> Result<Self, Error> {
        Self::of_lists(pool, core::array::from_fn(|k| list_of(decks[k])), seeds)
    }

    /// [`Fixture::new`] over linked-ready lists.
    fn of_lists(pool: &Pool, lists: [List; N], seeds: &[u64]) -> Result<Self, Error> {
        let l = link::link(pool, &lists).map_err(|r| Error::at("cmdr_set: link", r.by_reason))?;
        for k in 0..N {
            l.check(k, &FORMATS[FormatId::Commander as usize])
                .map_err(|e| Error::at("cmdr_set: deck check", (k, e)))?;
        }
        if l.commanders.iter().any(|c| c.len() != 1) {
            return Err(Error::at("cmdr_set", "one commander a deck"));
        }
        let commanders = core::array::from_fn(|k| [l.commanders[k][0]]);
        let libraries: [Vec<u16>; N] = core::array::from_fn(|k| l.decks[k].clone());
        let facts = CardFacts::build(&l.book, l.book.len() as u16);
        let real = Real {
            lowerable: l.book.len(),
            book: l.book,
            decks: libraries.clone(),
            names: l.names,
            colours: [0; 4],
            spells: [SPELLS; 4],
            facts: l.facts,
        };
        // `Uniform` is never asked: every answer comes through `play_at`.
        let mut fx = Self {
            world: RealWorld::unstarted(real, Policy::Uniform),
            libraries,
            commanders,
            facts,
            games: Vec::with_capacity(seeds.len()),
            codes: Box::new([0; 512]),
        };
        for &seed in seeds {
            let g = fx.record(seed)?;
            fx.games.push(g);
        }
        Ok(fx)
    }

    /// Game number `n` from reset, at [`seed_of`]`(n)`.
    fn start(&mut self, n: u64) -> Result<Decision, Error> {
        let libraries: [&[u16]; N] = core::array::from_fn(|k| self.libraries[k].as_slice());
        let commanders: [&[u16]; N] = core::array::from_fn(|k| self.commanders[k].as_slice());
        self.world
            .reset_commander(&libraries, &commanders, seed_of(n), OPTIONS)
    }

    fn record(&mut self, seed: u64) -> Result<Game, Error> {
        let mut d = self.start(seed)?;
        let mut ask = Asker::new(seed);
        let mut out = Game {
            seed,
            answers: Vec::new(),
            hash: 0xcbf2_9ce4_8422_2325,
            turns: 0,
            stalls: 0,
            permanents: 0,
            tokens: 0,
            stack: 0,
        };
        loop {
            let n = self.world.posed(&d, &mut self.codes).3;
            let b = ask.view(&self.world)?;
            out.permanents = out.permanents.max(b[0]);
            out.tokens = out.tokens.max(b[1]);
            out.stack = out.stack.max(b[2]);
            let codes = &self.codes[..n];
            let a = ask.answer(&d, codes, attach(&self.world, &self.facts));
            out.hash = fold(out.hash, u64::from(d.answerer) << 8 | d.kind as u64);
            out.hash = codes.iter().fold(out.hash, |h, &c| fold(h, u64::from(c)));
            out.hash = fold(out.hash, u64::from(a));
            out.answers.push(a);
            match self.world.play_at::<NoJournal>(&d, a)? {
                Outcome::Decision(next) if out.answers.len() < CAP => d = next,
                Outcome::Over => break,
                o => return Err(Error::at("cmdr_set: unfinished game", (seed, o))),
            }
        }
        out.turns = self.world.stats.turns;
        out.stalls = self.world.cmdr.stalls;
        Ok(out)
    }

    /// Plays game `k` again from reset to end with its kept answers. Never
    /// inlined: a profiler splits a run into games at this symbol.
    #[inline(never)]
    fn replay(&mut self, k: usize) -> Result<u64, Error> {
        let mut d = self.start(self.games[k].seed)?;
        let last = self.games[k].answers.len() - 1;
        for i in 0..=last {
            let a = self.games[k].answers[i];
            self.world.posed(&d, &mut self.codes);
            match self.world.play_at::<NoJournal>(&d, a)? {
                Outcome::Decision(next) if i < last => d = next,
                Outcome::Over if i == last => {}
                o => return Err(Error::at("cmdr_set: the replay left its game", (k, i, o))),
            }
        }
        Ok(last as u64 + 1)
    }

    /// Plays every recorded game again and, at each decision, compares the
    /// incremental `chars` of every slot with a rebuild from zero (D11): a
    /// slot a refresh wrongly left out is silent wrong play. Returns the
    /// decisions checked; the first difference is the error.
    pub fn check_views(&mut self) -> Result<u64, Error> {
        let (mut g, mut inc) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let mut full = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let mut checked = 0;
        for k in 0..self.games.len() {
            let mut d = self.start(self.games[k].seed)?;
            for i in 0..self.games[k].answers.len() {
                let (live, derived, program, _) = self.world.posed(&d, &mut self.codes);
                (*g, *inc, *full) = (*live, *derived, Dv::ZERO);
                for v in [&mut inc, &mut full] {
                    gx_view::chars::pull(&*g, &mut **v, &program, &mut *x)
                        .map_err(Error::of("cmdr_set: chars"))?;
                }
                // `gen` and `changed` are an entry's history, not its value.
                let entry = |v: &Dv, si: usize| {
                    gx_view::chars::get(&v.view(), si).map(|mut e| {
                        (e.r#gen, e.changed) = (0, 0);
                        e
                    })
                };
                if let Some(si) = (0..g.slots.len()).find(|&s| entry(&inc, s) != entry(&full, s)) {
                    let at = (self.games[k].seed, i, si);
                    return Err(Error::at(
                        "cmdr_set: chars differ (seed, decision, slot)",
                        at,
                    ));
                }
                checked += 1;
                let a = self.games[k].answers[i];
                match self.world.play_at::<NoJournal>(&d, a)? {
                    Outcome::Decision(next) => d = next,
                    _ => break,
                }
            }
        }
        Ok(checked)
    }

    /// `n` units: every recorded game, `n` times, under the armed allocator.
    pub fn run(&mut self, n: u64) -> Result<Run, Error> {
        let armed = gx_alloc::check::arm();
        let mut work = 0;
        let mut res = Ok(());
        'units: for _ in 0..n {
            for k in 0..self.games.len() {
                match self.replay(k) {
                    Ok(w) => work += w,
                    Err(e) => {
                        res = Err(e);
                        break 'units;
                    }
                }
            }
        }
        let allocs = armed.disarm();
        res?;
        Ok(Run {
            allocs,
            bytes: 0,
            work,
        })
    }
}

/// Opens the pool; `Ok(None)` when the release is absent.
pub fn pool() -> Result<Option<Pool>, Error> {
    match Pool::load() {
        Ok(p) => Ok(Some(p)),
        Err(Missing::Absent) => Ok(None),
        Err(e) => Err(Error::at("real cards", e)),
    }
}

/// The row of `TABLES[T]`: prints one line per recorded game, then measures
/// `n` units. Skips (zero work) when the card release is absent.
pub fn run<const T: usize>(n: u64) -> Result<Run, Error> {
    let t = &TABLES[T];
    let Some(pool) = pool()? else {
        eprintln!("{}: SKIP: {}", t.name, gx_front::ogram::ABSENT);
        return Ok(Run::default());
    };
    let mut fx = Fixture::new(&pool, &t.decks, t.seeds)?;
    for g in &fx.games {
        println!("{g}");
    }
    fx.run(n)
}

/// What [`table`] does with its games.
#[derive(Clone, Copy, Debug)]
pub enum Task {
    /// Measures this many units.
    Units(u64),
    /// Checks the views ([`Fixture::check_views`]).
    Check,
    /// Prints what each span costs ([`Fixture::trace`]).
    Trace(Spans),
}

/// `task` over any four lists: the games' lines, then the task's, as text;
/// `Ok(None)` when the release is absent.
pub fn table(decks: &[&str; N], seeds: &[u64], task: Task) -> Result<Option<String>, Error> {
    table_with(decks, seeds, task, false)
}

/// The lists of `decks` with each card the compiler refuses replaced by a
/// stand-in ([`stand_in`], as the training games do), and how many were
/// replaced in each. The stock is read only when a list needs one.
fn stood_lists(pool: &Pool, decks: &[&str; N]) -> Result<([List; N], [usize; N]), Error> {
    let read: [Vec<Resolved>; N] = core::array::from_fn(|k| {
        ids_tsv(decks[k])
            .into_iter()
            .zip(1..)
            .map(|((count, id, section), at)| Resolved {
                line: Line {
                    count,
                    name: String::new(),
                    section,
                    at,
                },
                oracle: Some(id),
                by_name: false,
                disagree: false,
                nearest: Vec::new(),
            })
            .collect()
    });
    let needs = |l: &[Resolved]| {
        l.iter().any(|r| {
            r.oracle
                .as_deref()
                .is_none_or(|id| !pool.reasons(id).is_empty())
        })
    };
    let stock = if read.iter().any(|l| needs(l)) {
        Some(Stock::load(pool).map_err(|e| Error::at("cmdr_set: stand-in stock", e))?)
    } else {
        None
    };
    let mut counts = [0; N];
    let lists = core::array::from_fn(|k| match &stock {
        Some(st) if needs(&read[k]) => {
            let s = stand_in(&read[k], pool, st);
            counts[k] = s.pairs.len();
            (names::list_of(&s.lines), s.failures)
        }
        _ => (names::list_of(&read[k]), Vec::new()),
    });
    let failed: Vec<_> = lists
        .iter()
        .flat_map(|(_, f): &(List, Vec<String>)| f.clone())
        .collect();
    if !failed.is_empty() {
        return Err(Error::at("cmdr_set: stand-in", failed));
    }
    Ok((lists.map(|(l, _)| l), counts))
}

/// [`table`], with `standins`: a card that does not compile is replaced as
/// training does, and a line `stand-ins: a b c d` (the count in each seat's
/// list) follows the games. Without it such a card fails to link.
pub fn table_with(
    decks: &[&str; N],
    seeds: &[u64],
    task: Task,
    standins: bool,
) -> Result<Option<String>, Error> {
    let Some(pool) = pool()? else {
        return Ok(None);
    };
    let (mut fx, stood) = if standins {
        let (lists, counts) = stood_lists(&pool, decks)?;
        (Fixture::of_lists(&pool, lists, seeds)?, Some(counts))
    } else {
        (Fixture::new(&pool, decks, seeds)?, None)
    };
    let mut out: String = fx.games.iter().map(|g| format!("{g}\n")).collect();
    if let Some([a, b, c, d]) = stood {
        out += &format!("stand-ins: {a} {b} {c} {d}\n");
    }
    match task {
        Task::Check => {
            let c = fx.check_views()?;
            out += &format!("views: {c} decisions, chars equal a rebuild from zero at each\n");
        }
        Task::Trace(spans) => {
            for (k, &seed) in seeds.iter().enumerate() {
                let s = fx.trace(k, spans)?;
                out.extend(s.iter().map(|s| trace::line(seed, s)));
            }
            if let Spans::Decisions(t) = spans {
                out +=
                    &format!("note: the decisions of turn {t} only, not a search over the game\n");
            }
        }
        Task::Units(n) => {
            let r = fx.run(n)?;
            let (a, b, w) = (r.allocs, r.bytes, r.work);
            out += &format!("bench=cmdr_table seats=4 n={n} allocs={a} bytes={b} work={w}\n");
        }
    }
    Ok(Some(out))
}
