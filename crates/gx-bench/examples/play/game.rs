//! One seeded four-seat game: a table linked once per worker and order, and a
//! play loop that returns the program for the next seed (the same seating as
//! `playable::play`, with a decision cap and a decision hash).

use gx_bench::real::{Real, RealBook};
use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::{Reach, SPELLS};
use gx_bench::transition::n4::{Policy, RealWorld, Seating};
use gx_blob::StoreCodec;
use gx_core::control::{DecisionKind, Outcome, Topic, game::Options};
use gx_encode::facts::CardFacts;
use gx_policy::Policies;
use gx_policy::watch::Counts;
use gx_prog::card::DeckFacts;
use gx_state::journal::{Full, NoJournal};
use gx_state::store::n4::Store;

use super::ledger::{self, Cards};
use super::live;
use super::metrics::Metrics;
use super::peaks::Peaks;
use super::policy_seat::PolicySeat;
use super::runfile;
use super::search::Search;
use super::seat;
use super::trace::{Trace, quiet, reapply, take_panic};
use super::watched::Eye;

/// The turn cap per game (`gx-bench --decks`' default).
pub const TURNS: u32 = 240;

/// What every game of a run starts with, apart from its seed and decks: the
/// run file's `[game]`.
#[derive(Clone, Copy, Debug)]
pub struct Setup {
    /// The engine's game options.
    pub options: Options,
    /// The engine policy the four seats play ([`policy_of`]); a search
    /// seat's unsearched decisions too.
    pub policy: Policy,
    /// Per seat position: the `[seat.search]` settings of a search seat.
    pub search: [Option<Search>; 4],
    /// Per seat position: the registry name of a policy seat's bot
    /// (`policy_seat.rs`).
    pub bots: [Option<&'static str>; 4],
    /// `[game] seats`: 4 (Commander) or 2 (Limited, the order's first two).
    pub seats: usize,
    /// `[run] record`: play with the `Full` journal and reach counts.
    pub record: bool,
    /// `[run] max_turns`: a game past this turn ends as `turncap`.
    pub max_turns: u32,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            options: Options::DEFAULT,
            policy: Policy::Commander,
            search: [None; 4],
            bots: [None; 4],
            seats: 4,
            record: true,
            max_turns: TURNS,
        }
    }
}

impl Setup {
    /// The setup a run file asks for.
    pub fn of(rf: &super::RunFile, policies: &Policies) -> Self {
        Setup {
            options: Options {
                autopay: rf.run.game.autopay,
            },
            search: core::array::from_fn(|k| rf.seats[k].search),
            bots: core::array::from_fn(|k| {
                let p = rf.seats[k].policy.as_str();
                policies
                    .info(p)
                    .filter(|_| runfile::is_bot(p))
                    .map(|i| i.name)
            }),
            seats: usize::from(rf.run.game.seats),
            record: rf.run.record,
            max_turns: rf.run.max_turns,
            ..Setup::default()
        }
    }

    /// The same setup with the policies of seat positions 0 and 1 exchanged:
    /// the second game of a `seat_swap` pair, on the same deal.
    pub fn swapped(&self) -> Self {
        let mut s = *self;
        s.search.swap(0, 1);
        s.bots.swap(0, 1);
        s
    }
}

/// What a linked table keeps the same for every seed, apart from the program.
pub struct Table {
    libraries: [Vec<u16>; 4],
    commanders: [Option<u16>; 4],
    partners: [Option<u16>; 4],
    colours: [u8; 4],
    names: Vec<String>,
    facts: Vec<DeckFacts>,
    lowerable: usize,
    policy: Policy,
    /// The printed card facts a policy seat reads, built when a seat is one.
    card_facts: Option<CardFacts>,
    /// Each dense card id's Oracle id and activated-ability count, for the ledger.
    cards: Cards,
}

/// The engine policy a run's seat names stand for: one name for all four
/// seats (the bench world plays one policy), `""` the Commander policy.
pub fn policy_of(seats: &str) -> Result<Policy, String> {
    let mut names = seats.split(',').filter(|s| !s.is_empty());
    let first = names.next().unwrap_or("commander");
    if names.any(|n| n != first) {
        return Err(format!("seats `{seats}`: the four seats play one policy"));
    }
    match first {
        "commander" => Ok(Policy::Commander),
        "uniform" => Ok(Policy::Uniform),
        p => Err(format!("unknown policy `{p}`")),
    }
}

/// Links `four` once: the table and its program.
pub fn link_table(
    pool: &Pool,
    four: &[List],
    policy: Policy,
    bots: bool,
) -> Result<(Table, RealBook), String> {
    let l = link::link(pool, four).map_err(|r| {
        format!(
            "link refused: {} cards blocked, {} reasons",
            r.cards.len(),
            r.by_reason.len()
        )
    })?;
    if let Some(k) = l.commanders.iter().position(|c| c.len() > 2) {
        return Err(format!("seat {k}: more than two commanders (CR 702.124g)"));
    }
    let cmdr = |k: usize| l.commanders.get(k).and_then(|c| c.first()).copied();
    let partner = |k: usize| l.commanders.get(k).and_then(|c| c.get(1)).copied();
    let cards = Cards::of(pool, four, &l.book);
    let table = Table {
        libraries: core::array::from_fn(|k| l.decks.get(k).cloned().unwrap_or_default()),
        commanders: core::array::from_fn(cmdr),
        partners: core::array::from_fn(partner),
        colours: core::array::from_fn(|k| {
            cmdr(k)
                .and_then(|c| l.facts.get(usize::from(c)))
                .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
        }),
        names: l.names.clone(),
        facts: l.facts.clone(),
        lowerable: l.book.len(),
        policy,
        card_facts: bots.then(|| {
            let cards = u16::try_from(l.book.len()).unwrap_or(u16::MAX);
            CardFacts::build(&l.book, cards)
        }),
        cards,
    };
    Ok((table, l.book))
}

/// What one game did, apart from its identity.
pub struct Played {
    pub outcome: &'static str,
    pub message: Option<String>,
    pub winners: u8,
    pub turns: u32,
    pub decisions: u64,
    pub hash: u64,
    pub casts: u32,
    pub commander_casts: u32,
    pub stalls: u32,
    /// Allocations in the play loop outside a signed-off scope.
    pub allocs: u32,
    /// Undone and repeated actions, and decisions with no answer.
    pub watched: Counts,
}

impl Played {
    fn failed(outcome: &'static str, message: String) -> Self {
        Played {
            outcome,
            message: Some(message),
            winners: 0,
            turns: 0,
            decisions: 0,
            hash: 0,
            casts: 0,
            commander_casts: 0,
            stalls: 0,
            allocs: 0,
            watched: Counts::default(),
        }
    }

    /// A game that did not run: a link or seating failure.
    pub fn error(message: String) -> Self {
        Self::failed("error", message)
    }

    /// A game that panicked.
    pub fn panic(message: String) -> Self {
        Self::failed("panic", message)
    }
}

/// What a game may be asked for beyond its play.
#[derive(Default)]
pub struct Extras<'a> {
    /// Tests only: panic when the game reaches this decision.
    pub panic_at: Option<u64>,
    /// Record the game; a panic is then caught inside the game.
    pub trace: Option<&'a mut Trace>,
    /// Per-seat metrics to add this game to.
    pub metrics: Option<&'a mut Metrics>,
    /// Pool peaks to add this game to.
    pub peaks: Option<&'a mut Peaks>,
    /// The policy seats of this game, by seat position.
    pub bots: [Option<PolicySeat>; 4],
    /// The actions this game used, for the card ledger.
    pub ledger: Option<ledger::Game>,
}

impl Extras<'_> {
    /// After `d` was answered in `w`: the metrics and the pool peaks read it.
    fn answered(&mut self, w: &RealWorld, d: &gx_core::control::Decision) {
        if let Some(m) = self.metrics.as_deref_mut() {
            m.after(w, d, w.stats.chosen);
        }
        if let Some(p) = self.peaks.as_deref_mut() {
            p.sample(w);
        }
    }
}

/// The play loop's running state, kept outside the loop so a panic leaves it.
struct Drive {
    h: u64,
    allocs: u32,
    outcome: &'static str,
    message: Option<String>,
    /// The run's setup: which seats search.
    setup: Setup,
    /// The game seed (a search seat's decision seeds derive from it).
    seed: u64,
    /// Each search seat's memory.
    mem: [seat::Memory; 4],
    eye: Eye,
}

fn drive(
    w: &mut RealWorld,
    mut d: gx_core::control::Decision,
    cap: u64,
    x: &mut Extras,
    st: &mut Drive,
    facts: Option<&CardFacts>,
    cards: &Cards,
) {
    while w.stats.turns <= st.setup.max_turns {
        if w.stats.decisions >= cap {
            st.outcome = "deccap";
            break;
        }
        let key = u64::from(d.seat)
            | (u64::from(d.kind as u8) << 8)
            | (u64::from(d.topic as u8) << 16)
            | (u64::from(d.count) << 24)
            | (u64::from(d.frame) << 40);
        st.h ^= key;
        st.h = st.h.wrapping_mul(0x0100_0000_01b3);
        if let Some(t) = x.trace.as_deref_mut() {
            t.push(w.stats.decisions, w.stats.turns, &d, key, st.h);
            if d.kind == DecisionKind::Choose && d.topic == Topic::Target {
                t.listed(w.listed_seats(&d));
            }
        }
        if x.panic_at == Some(w.stats.decisions) {
            panic!("fault: forced panic at decision {}", w.stats.decisions);
        }
        if let Some(g) = x.ledger.as_mut() {
            g.seen(w, &d, cards, st.setup.seats);
        }
        if let Some(m) = x.metrics.as_deref_mut() {
            m.before(w, &d);
        }
        let seat_at = usize::from(d.answerer) % 4;
        live::posed(&d, w.stats.turns, w.store().turn_plan.cursor);
        let at = st.eye.look(w, &d);
        let r = match st.setup.search[seat_at] {
            // A search allocates its worlds: its seat's steps are not armed.
            Some(s) => {
                let m = &mut st.mem[usize::from(d.answerer) % 4];
                seat::play(w, &d, &s, m, st.seed, facts)
            }
            None if x.bots[seat_at].is_some() => bot_step(w, &d, x, st, facts, seat_at),
            None => {
                let armed = gx_alloc::check::arm();
                // An unrecorded game keeps no journal (`NoJournal`): the
                // illegal-action undo works without one (04 "Illegal actions").
                let r = if w.reach.is_some() {
                    w.play_j::<Full>(&d)
                } else {
                    w.play_j::<NoJournal>(&d)
                }
                .map_err(|e| format!("{e:?}"));
                st.allocs = st.allocs.saturating_add(armed.disarm());
                r
            }
        };
        live::applied(&d);
        st.eye.answered(at, &d, w.stats.chosen);
        x.answered(w, &d);
        if let Some(t) = x.trace.as_deref_mut() {
            t.answered(w.stats.chosen);
        }
        if let Some(g) = x.ledger.as_mut() {
            g.answered(w, w.stats.chosen);
        }
        match r {
            Ok(Outcome::Decision(next)) => d = next,
            Ok(Outcome::Over) => {
                st.outcome = "ended";
                break;
            }
            Ok(Outcome::Halt(k)) => {
                st.outcome = "error";
                st.message = Some(format!("halt: {k:?}"));
                break;
            }
            Err(e) => {
                st.outcome = "error";
                st.message = Some(e);
                break;
            }
        }
    }
}

/// Answers `d` for a policy seat and steps to the next outcome. A policy
/// that allocates in `choose` fails the game (`error`).
fn bot_step(
    w: &mut RealWorld,
    d: &gx_core::control::Decision,
    x: &mut Extras,
    st: &mut Drive,
    facts: Option<&CardFacts>,
    seat: usize,
) -> Result<Outcome, String> {
    let (Some(bot), Some(facts)) = (x.bots[seat].as_mut(), facts) else {
        return Err("a policy seat has no card facts".into());
    };
    let a = bot.answer(w, d, facts, st.seed);
    live::answered(d);
    if a.allocs > 0 {
        st.allocs = st.allocs.saturating_add(a.allocs);
        return Err(format!(
            "policy `{}` allocated {} time(s) in choose",
            bot.name(),
            a.allocs
        ));
    }
    seat::count_cast(w, d, a.index);
    let armed = gx_alloc::check::arm();
    let r = if w.reach.is_some() {
        w.play_at::<Full>(d, a.index)
    } else {
        w.play_at::<NoJournal>(d, a.index)
    }
    .map_err(|e| format!("{e:?}"));
    st.allocs = st.allocs.saturating_add(armed.disarm());
    r
}

impl Table {
    fn seating(&self, book: RealBook, seed: u64, setup: &Setup, record: bool) -> (Real, Seating) {
        // A two-seat game: the seats past it get no library, which ends the
        // seat list (`Seating::libraries`), and no commander.
        let two = setup.seats < 4;
        let seating = Seating {
            libraries: core::array::from_fn(|k| {
                if k < setup.seats {
                    self.libraries[k].clone()
                } else {
                    Vec::new()
                }
            }),
            commanders: if two { [None; 4] } else { self.commanders },
            partners: if two { [None; 4] } else { self.partners },
            seed,
            commander: !two,
            options: setup.options,
            policy: self.policy,
            record,
        };
        let real = Real {
            lowerable: self.lowerable,
            decks: self.libraries.clone(),
            names: self.names.clone(),
            colours: self.colours,
            spells: [SPELLS; 4],
            facts: self.facts.clone(),
            book,
        };
        (real, seating)
    }

    /// Folds the ledger of a clean game of the first `seats` seats into `t`.
    pub fn ledger_add(&self, t: &ledger::Shared, g: &ledger::Game, seats: usize) {
        let dealt = (0..seats.min(4))
            .flat_map(|k| {
                self.libraries[k]
                    .iter()
                    .copied()
                    .chain(self.commanders[k])
                    .chain(self.partners[k])
            })
            .collect();
        let mut t = t.lock().unwrap_or_else(|e| e.into_inner());
        t.add(&self.cards, &dealt, g);
    }

    /// Plays game number `n` to its end, the turn cap or `cap` decisions. The
    /// program comes back unless the game failed to seat or step.
    pub fn play(&self, book: RealBook, n: u64, cap: u64) -> (Played, Option<RealBook>) {
        self.play_ex(book, n, cap, &Setup::default(), &mut Extras::default())
    }

    /// [`Self::play`] with `x`: a fault to inject, a trace to fill. Game `n`
    /// is seeded `game_seed(NUMBERED, n)` (`docs/seeding.md`), never `n`.
    pub fn play_ex(
        &self,
        book: RealBook,
        n: u64,
        cap: u64,
        setup: &Setup,
        x: &mut Extras,
    ) -> (Played, Option<RealBook>) {
        let seed = gx_policy::seed::game_seed(gx_policy::seed::NUMBERED, n);
        // A trace needs the record whatever the run file says.
        let (real, seating) = self.seating(book, seed, setup, setup.record || x.trace.is_some());
        // A traced game logs into a replay record too (its bundle re-applies it).
        Reach::replay_next(x.trace.is_some());
        let seated = RealWorld::seat(real, seating);
        Reach::replay_next(false);
        let (mut w, d) = match seated {
            Ok(x) => x,
            Err(e) => return (Played::error(format!("seat: {e:?}")), None),
        };
        for (k, b) in x.bots.iter_mut().enumerate() {
            if let Some(b) = b {
                b.reset(seed, k as u8);
            }
        }
        let facts = self.card_facts.as_ref();
        let mut st = Drive {
            h: 0xcbf2_9ce4_8422_2325,
            allocs: 0,
            outcome: "turncap",
            message: None,
            setup: *setup,
            seed,
            mem: Default::default(),
            eye: Eye::new(),
        };
        let caught = if x.trace.is_some() {
            quiet(true);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                drive(&mut w, d, cap, x, &mut st, facts, &self.cards);
            }));
            quiet(false);
            r.is_err()
        } else {
            drive(&mut w, d, cap, x, &mut st, facts, &self.cards);
            false
        };
        if let Some(m) = x.metrics.as_deref_mut() {
            m.end(&w);
        }
        if let Some(p) = x.peaks.as_deref_mut() {
            p.end();
        }
        if let Some(t) = x.trace.as_deref_mut() {
            if let Some(r) = w.reach.as_deref() {
                t.rows = r.ring.rows().copied().collect();
                t.first_row = r.ring.oldest();
                t.chain = r.ring.hash();
            }
            t.reapplied = w
                .reach
                .as_deref()
                .and_then(|r| r.record.as_deref())
                .map(|rec| reapply(rec, w.store()));
            let mut buf = vec![0u8; <Store as StoreCodec>::BYTES];
            if let Ok(n) = w.store().encode(&mut buf) {
                buf.truncate(n);
                t.blob = buf;
            }
            if caught {
                t.panic = take_panic();
            }
        }
        if caught {
            let msg = x
                .trace
                .as_deref()
                .and_then(|t| t.panic.as_ref())
                .and_then(|p| p.text.lines().next())
                .unwrap_or("panic")
                .to_owned();
            let mut p = Played::panic(msg);
            p.decisions = w.stats.decisions;
            p.turns = w.stats.turns;
            return (p, None);
        }
        let mut h = st.h;
        let mut mix = |v: u64| {
            h ^= v;
            h = h.wrapping_mul(0x0100_0000_01b3);
        };
        mix(u64::from(w.stats.winners));
        for l in w.stats.life {
            mix(l as u64);
        }
        let played = Played {
            outcome: st.outcome,
            message: st.message,
            winners: w.stats.winners,
            turns: w.stats.turns,
            decisions: w.stats.decisions,
            hash: h,
            casts: w.stats.casts,
            commander_casts: w.cmdr.commander_casts,
            stalls: w.cmdr.stalls,
            allocs: st.allocs,
            watched: st.eye.counts(),
        };
        (played, Some(w.real.book))
    }
}

#[cfg(test)]
mod seed_tests {
    use std::path::Path;

    use gx_policy::seed::{NUMBERED, game_seed};

    use super::super::policies;
    use super::super::runfile::RunFile;

    /// [`super::Table::play_ex`] seeds game `n` with `game_seed(NUMBERED, n)`
    /// (#6238); the stall repro names the number whose seed is the store seed
    /// it stalled on, 887.
    #[test]
    fn the_stall_1994_repro_keeps_its_store_seed() {
        let text = include_str!("../../../../runs/stall-1994.toml");
        let rf = RunFile::parse(Path::new("stall-1994.toml"), text, policies())
            .unwrap_or_else(|e| panic!("{e}"));
        let (first, last) = rf.run.seeds;
        assert_eq!(
            (game_seed(NUMBERED, first), game_seed(NUMBERED, last)),
            (887, 887)
        );
    }
}
