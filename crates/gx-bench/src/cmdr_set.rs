//! `gx-bench::cmdr_set`: whole four-seat Commander games of pinned real decks,
//! one table per mechanic profile (`cmdr_<table>@4`, report-only).
//!
//! A table is four deck lists of Oracle ids and its seeds. Setup links the
//! lists ([`link::link`] lowers only their cards) and plays each seed once with
//! [`Hbot`] (the policy the search walks with, D26) and automatic payment,
//! keeping every answer. One measured unit then plays every seed again from
//! reset to end with the kept answers: the engine's setup, step, legal list and
//! apply, and no policy. `work` is the unit's decisions, so one row gives
//! instructions per decision and decisions per game.
//!
//! [`Game::hash`] folds every list and answer of a game. Two builds with equal
//! hashes played the same game, so their counts compare cost; unequal hashes
//! mean a different game, and only the count per decision is worth reading.
//!
//! A list never changes in place: a new deck is a new table version.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map
//! row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use core::fmt;

use gx_core::control::{Decision, Outcome, game};
use gx_encode::facts::CardFacts;
use gx_policy::seed::decision_seed;
use gx_policy::{Attach, Ctx, Hbot, Policy as _, answer_with_facts};
use gx_prog::format::{FORMATS, FormatId};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;
use gx_view::derive::Buffer;

use crate::real::{Missing, Real};
use crate::real_cmdr::SPELLS;
use crate::real_cmdr::link::{self, List, Pool};
use crate::real_cmdr::names::{Section, ids_tsv};
use crate::suite::{Error, Run};
use crate::transition::n4::{Dv, N, Policy, RealWorld, St};

/// Decisions after which a game is a loop, never a result.
pub const CAP: usize = 20_000;

/// One bench table: four pinned lists and the seeds one unit plays.
pub struct Table {
    /// The row's name.
    pub name: &'static str,
    /// Each seat's list, `count<TAB>Oracle id<TAB>section` lines.
    pub decks: [&'static str; N],
    /// The seeds of one unit.
    pub seeds: &'static [u64],
}

/// One recorded game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// The game's seed.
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

impl Game {
    /// Keeps the widest board and the deepest stack seen so far.
    fn seen(&mut self, g: &mut St) {
        let r = EmitStore::regions(g);
        let stack = zone::segment(r.order, r.zones, r.index, zone::stack(N)).len();
        let on = r.slots.iter().filter(|s| s.zone == zone::battlefield(N));
        let (mut permanents, mut tokens) = (0, 0);
        for s in on {
            permanents += 1;
            tokens += usize::from(s.status & zone::status::TOKEN != 0);
        }
        self.permanents = self.permanents.max(permanents);
        self.tokens = self.tokens.max(tokens);
        self.stack = self.stack.max(stack);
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
        let lists: [List; N] = core::array::from_fn(|k| list_of(decks[k]));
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
            games: Vec::with_capacity(seeds.len()),
            codes: Box::new([0; 512]),
        };
        for &seed in seeds {
            let g = fx.record(seed, &facts)?;
            fx.games.push(g);
        }
        Ok(fx)
    }

    fn start(&mut self, seed: u64) -> Result<Decision, Error> {
        let libraries: [&[u16]; N] = core::array::from_fn(|k| self.libraries[k].as_slice());
        let commanders: [&[u16]; N] = core::array::from_fn(|k| self.commanders[k].as_slice());
        self.world
            .reset_commander(&libraries, &commanders, seed, OPTIONS)
    }

    fn record(&mut self, seed: u64, facts: &CardFacts) -> Result<Game, Error> {
        let mut d = self.start(seed)?;
        let mut pols: [Hbot; N] = core::array::from_fn(|s| {
            let mut p = Hbot::new();
            p.reset(seed, s as u8);
            p
        });
        let mut ords = [0u32; N];
        // The policy reads a copy, as the play runner's seats do: a view it
        // pulls must not leave the game's own caches warmer than a replay's.
        let (mut g, mut dv) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let mut x = Box::new(Scratch::ZERO);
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
            let s = usize::from(d.answerer);
            let (live, derived, program, n) = self.world.posed(&d, &mut self.codes);
            (*g, *dv) = (*live, *derived);
            let codes = &self.codes[..n];
            gx_view::chars::pull(&*g, &mut *dv, &program, &mut *x)
                .map_err(Error::of("cmdr_set: chars"))?;
            out.seen(&mut g);
            let cx = Ctx {
                seed: decision_seed(seed, d.answerer, u64::from(ords[s])),
                seat: d.answerer,
                ordinal: ords[s],
                turn: g.turn_plan.turn_no,
            };
            ords[s] += 1;
            let attach = Attach {
                names: program.choosable_names(),
                facts: Some(facts),
            };
            let view = Some(dv.view());
            let a = answer_with_facts(&mut pols[s], &mut *g, view, &d, codes, &cx, attach);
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

/// The same measurement over any four lists: the games' lines and the bench
/// line as text, `Ok(None)` when the release is absent. With no `n`, checks
/// the views ([`Fixture::check_views`]) and measures nothing.
pub fn table(decks: &[&str; N], seeds: &[u64], n: Option<u64>) -> Result<Option<String>, Error> {
    let Some(pool) = pool()? else {
        return Ok(None);
    };
    let mut fx = Fixture::new(&pool, decks, seeds)?;
    let mut out: String = fx.games.iter().map(|g| format!("{g}\n")).collect();
    let Some(n) = n else {
        let c = fx.check_views()?;
        out += &format!("views: {c} decisions, chars equal a rebuild from zero at each\n");
        return Ok(Some(out));
    };
    let r = fx.run(n)?;
    let (a, b, w) = (r.allocs, r.bytes, r.work);
    out += &format!("bench=cmdr_table seats=4 n={n} allocs={a} bytes={b} work={w}\n");
    Ok(Some(out))
}
