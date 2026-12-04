//! A real four-seat Commander game of `gx-bench::real_cmdr`'s decks, or of
//! four fixed deck lists a test keeps ([`link_fixture`]), driven by
//! `gx_policy::answer_with_facts`: the `hbot` harness (HB2), a copy of the
//! `heuristic` harness that attaches the printed card facts table a policy
//! reads through `SeatView::facts_of`. The shape is `gx-encode`'s conformance
//! driver; the policy here is a `Policy`, not a hand-written chooser.

use gx_bench::real::{Missing, RealBook};
use gx_bench::real_cmdr::{self, RealCmdr, link};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_core::legal;
use gx_encode::{Board, CardFacts, Pending, SeatView};
use gx_policy::{Attach, Hbot, Heuristic, Policy};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_view::derive::Buffer;

pub type St = n4::Store;
pub type Dv = n4::Derived;
pub const N: usize = n4::N;

/// Decisions after which a game that has not ended fails the test (a game
/// of these decks ends far sooner; a loop does not).
pub const MAX_DECISIONS: u64 = 400_000;

/// The real Commander decks; a missing release fails the test with the
/// reason (the encode conformance test skips: a policy test must not).
#[allow(dead_code)]
pub fn load() -> RealCmdr {
    match real_cmdr::load() {
        Ok(c) => c,
        Err(Missing::Absent) => panic!(
            "the real Commander decks are absent, so no game was played: {}",
            gx_front::ogram::ABSENT
        ),
        Err(Missing::Broken(e)) => panic!("{e}"),
    }
}

/// The four decks a game is played from: the deck picker's ([`load`]), or the
/// fixed lists kept with a test ([`link_fixture`]).
pub trait Table {
    /// The game's program.
    fn book(&self) -> &RealBook;
    /// Each seat's library as card ids, in library order.
    fn decks(&self) -> [&[u16]; N];
    /// Each seat's commander.
    fn commanders(&self) -> [u16; N];
}

impl Table for RealCmdr {
    fn book(&self) -> &RealBook {
        &self.book
    }

    fn decks(&self) -> [&[u16]; N] {
        core::array::from_fn(|k| self.decks[k].as_slice())
    }

    fn commanders(&self) -> [u16; N] {
        self.commanders
    }
}

/// Four fixed deck lists, by Oracle id, linked into one program: a test's own
/// table, so the deck picker cannot move the game under it.
pub struct Fixed {
    pub book: RealBook,
    pub decks: [Vec<u16>; N],
    pub commanders: [u16; N],
}

impl Table for Fixed {
    fn book(&self) -> &RealBook {
        &self.book
    }

    fn decks(&self) -> [&[u16]; N] {
        core::array::from_fn(|k| self.decks[k].as_slice())
    }

    fn commanders(&self) -> [u16; N] {
        self.commanders
    }
}

impl Fixed {
    /// [`link`]'s game as a table, checked for shape: a commander and 99
    /// cards per deck.
    fn linked(l: link::Linked) -> Fixed {
        let commanders: [u16; N] = core::array::from_fn(|k| {
            let c: &[u16] = l.commanders.get(k).map_or(&[], Vec::as_slice);
            assert_eq!(c.len(), 1, "deck {k}: one commander");
            c[0]
        });
        let decks: [Vec<u16>; N] = core::array::from_fn(|k| {
            let d = l.decks.get(k).cloned().unwrap_or_default();
            let want = real_cmdr::SPELLS + real_cmdr::BASICS;
            assert_eq!(d.len(), want, "deck {k}: {want} cards");
            d
        });
        Fixed {
            book: l.book,
            decks,
            commanders,
        }
    }
}

/// Links the four deck lists in `text` into one program of their cards: one
/// tab-separated `<deck> <C|M> <count> <Oracle id>` line each, in library
/// order, `#` lines comments. A card that no longer links or compiles, or an
/// absent release, fails loudly with the card's Oracle id: a policy table is
/// never skipped.
pub fn link_fixture(text: &str) -> Fixed {
    let pool = match link::Pool::load() {
        Ok(p) => p,
        Err(Missing::Absent) => panic!(
            "the real Commander decks are absent, so no game was played: {}",
            gx_front::ogram::ABSENT
        ),
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    match link::link(&pool, &lists(text)) {
        Ok(l) => Fixed::linked(l),
        Err(r) => panic!("{}", refused(&r)),
    }
}

/// The fixed lists' lines as [`link::List`]s, one per deck.
fn lists(text: &str) -> [link::List; N] {
    let mut out: [link::List; N] = Default::default();
    for (at, raw) in (1u32..).zip(text.lines()) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut f = line.split('\t');
        let deck: usize = f
            .next()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(usize::MAX);
        let section = f.next().map(str::trim).unwrap_or("");
        let count: u32 = f.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        let id = f.next().map(str::trim).unwrap_or("");
        assert!(
            id.is_empty() || f.next().is_none(),
            "line {at}: past the fourth field"
        );
        let list = out
            .get_mut(deck)
            .unwrap_or_else(|| panic!("line {at}: no deck {deck}"));
        assert!(!id.is_empty(), "line {at}: no Oracle id");
        match (section, count) {
            ("C", 1) => list.commanders.push(id.to_owned()),
            ("M", n) if n > 0 => list.main.push((id.to_owned(), n)),
            _ => panic!("line {at}: expected `C 1` or `M <count>`, got `{section} {count}`"),
        }
    }
    out
}

/// Why the fixed lists were refused: each reason's cards, then each blocked
/// card's Oracle id and reasons.
fn refused(r: &link::Refused) -> String {
    let mut out = String::from("the fixed deck lists do not link:");
    for (reason, n) in &r.by_reason {
        out.push_str(&format!("\n  {n} card(s): {reason}"));
    }
    for (line, reasons) in &r.cards {
        out.push_str(&format!("\n  {line}: {}", reasons.join(", ")));
    }
    out
}

/// One game's store, derived data and scratch.
pub struct Game<'c, T: Table> {
    pub g: Box<St>,
    pub d: Box<Dv>,
    pub x: Box<Scratch>,
    pub c: &'c T,
}

impl<'c, T: Table> Game<'c, T> {
    /// A Commander game of `c`'s decks at `seed`, stepped to its first
    /// decision.
    pub fn start(c: &'c T, seed: u64, autopay: bool) -> (Self, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Game {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            c,
        };
        let decks = c.decks();
        let commanders = c.commanders();
        let lists: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&commanders[i]));
        let setup = Setup {
            decks: &decks,
            life: commander::starting_life(0, N).unwrap_or(40),
            format: 0,
        };
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, c.book(), &mut *w.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
            commander::start_with(&mut cx, &setup, &lists, Options { autopay }).expect("start");
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, c.book(), &mut *w.x);
        let o = step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env)
            .expect("first step");
        let Outcome::Decision(d) = o else {
            panic!("no first decision: {o:?}")
        };
        (w, d)
    }

    /// The posed decision's legal list.
    pub fn codes(&mut self, d: &Decision) -> Vec<u32> {
        if let Some(c) = legal::posed(&*self.x, &*self.g, d) {
            return c.to_vec();
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.c.book(), &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else {
            return Vec::new();
        };
        let mut out = vec![0u32; usize::from(d.count)];
        let mut sink = legal::Sink::all(&mut out);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        out
    }

    /// Answers `d` with action `i`.
    pub fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.c.book(), &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .expect("apply")
    }

    /// The turn number.
    pub fn turn(&self) -> u32 {
        self.g.turn_plan.turn_no
    }
}

/// Turns after which a game that has not ended is stopped (a cap, not a
/// failure: the policy does not aim to win).
pub const TURN_CAP: u32 = 300;

/// What a played game left behind.
#[derive(Debug, PartialEq, Eq)]
pub struct Played {
    /// Each seat's answers, in the order it gave them.
    pub answers: [Vec<u16>; N],
    /// The turn the game ended in, or stopped at.
    pub turn: u32,
    /// The game hit [`TURN_CAP`] before it ended.
    pub capped: bool,
    /// The winners' seat mask (0 while the game runs or when capped).
    pub winners: u8,
}

/// Sees each decision after its answer and before it is applied.
pub type Observer<'o> = dyn FnMut(&SeatView<'_>, &Pending<'_>, u16) + 'o;

/// The printed card facts of `c`'s program, built once per game (HB1b).
pub fn facts<T: Table>(c: &T) -> CardFacts {
    let cards = u16::try_from(c.book().len()).expect("a program of cards");
    CardFacts::build(c.book(), cards)
}

/// Plays `seed` to its end (or [`TURN_CAP`]) with one policy per seat, each
/// reset for the game first, with automatic payment `autopay`. Every call
/// to `answer_with_facts` runs armed: any allocation in it fails the test.
/// `obs` sees every decision with the answer given and the facts attached.
/// A halted game (a capacity stall) panics.
pub fn play<P: Policy, T: Table>(
    c: &T,
    seed: u64,
    autopay: bool,
    pols: &mut [P; N],
    obs: &mut Observer<'_>,
) -> Played {
    for (s, p) in pols.iter_mut().enumerate() {
        p.reset(seed, s as u8);
    }
    let (mut w, mut d) = Game::start(c, seed, autopay);
    let facts = facts(c);
    let attach = Attach {
        names: &[],
        facts: Some(&facts),
    };
    let mut ordinal = [0u32; N];
    let mut played = Played {
        answers: Default::default(),
        turn: 0,
        capped: false,
        winners: 0,
    };
    let mut n = 0u64;
    loop {
        n += 1;
        assert!(n < MAX_DECISIONS, "seed {seed}: no end after {n} decisions");
        if w.turn() > TURN_CAP {
            played.turn = w.turn();
            played.capped = true;
            return played;
        }
        let codes = w.codes(&d);
        let seat = usize::from(d.answerer);
        let cx = gx_policy::Ctx {
            seed,
            seat: d.answerer,
            ordinal: ordinal[seat],
            turn: w.turn(),
        };
        let needs = pols[seat].info().needs_chars;
        if needs {
            gx_view::chars::pull(&*w.g, &mut *w.d, c.book(), &mut *w.x).expect("chars");
        }
        let armed = gx_alloc::check::arm();
        let chars = needs.then(|| w.d.view());
        let i = gx_policy::answer_with_facts(
            &mut pols[seat],
            &mut *w.g,
            chars,
            &d,
            &codes,
            &cx,
            attach,
        );
        assert_eq!(
            armed.disarm(),
            0,
            "seed {seed}: an allocation inside answer"
        );
        assert!(
            usize::from(i) < codes.len().max(1),
            "an index below the list"
        );
        {
            let ch = needs.then(|| w.d.view());
            let v = SeatView::new(Board::new(&mut *w.g, ch), d.answerer);
            obs(&v, &Pending::of(&d, &codes).with_facts(&facts), i);
        }
        ordinal[seat] += 1;
        played.answers[seat].push(i);
        match w.apply(&d, i) {
            Outcome::Decision(next) => d = next,
            Outcome::Over => {
                played.turn = w.turn();
                played.winners = w.g.header.seat_fields[5];
                return played;
            }
            Outcome::Halt(k) => panic!("seed {seed}: halted at {k:?} after {n} decisions"),
        }
    }
}

/// Plays `seed` with [`Hbot`] in every seat and answers a parallel
/// [`Heuristic`] at every decision (fed every decision, so its memory is the
/// state it would hold in a game of its own). At each decision `want`
/// accepts, asserts `Hbot` gave the heuristic's answer, and returns how many
/// it compared. The allocator check stays around `Hbot`'s own answer.
#[allow(dead_code)]
pub fn compare_with_heuristic<T: Table>(
    c: &T,
    seed: u64,
    want: impl Fn(&Pending<'_>) -> bool,
) -> u32 {
    let mut hs: [Heuristic; N] = core::array::from_fn(|_| Heuristic::new());
    for (s, h) in hs.iter_mut().enumerate() {
        h.reset(seed, s as u8);
    }
    let mut ord = [0u32; N];
    let mut pols: [Hbot; N] = core::array::from_fn(|_| Hbot::new());
    let mut n = 0u32;
    play(c, seed, true, &mut pols, &mut |v, p, i| {
        let seat = usize::from(v.seat());
        let cx = gx_policy::Ctx {
            seed,
            seat: v.seat(),
            ordinal: ord[seat],
            turn: v.turn(),
        };
        let j = hs[seat].choose(v, p, &cx);
        if want(p) {
            assert_eq!(
                i, j,
                "seed {seed} seat {seat}: hbot differs from heuristic at {:?}/{:?}",
                p.kind, p.topic
            );
            n += 1;
        }
        ord[seat] += 1;
    });
    n
}
