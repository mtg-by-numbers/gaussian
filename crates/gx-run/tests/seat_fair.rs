//! A whole search seat, over real four-seat Commander games (evalmix C10;
//! plan sections 3.4 and 3.5): what it cannot see cannot change what it does,
//! and what the other seats run cannot change it either.
//!
//! - **Hidden cards.** A game with a search seat of a different setting at each
//!   seat. Each seat has a twin: the same arm, reset alike and asked every
//!   decision the seat is asked, so it holds the same memory (previous
//!   decision, declaration variant, payment plan, base policy) as long as it
//!   answers alike. The twin answers from `P+` of the true store
//!   (`seat_fair/edit.rs`), with a zeroed `derived` and `Scratch`, so its
//!   views are rebuilt from the edited store; it must answer as the seat did,
//!   at every decision: the search, `macro_step`, `Follow`, and the base and
//!   fallback answers. Two negative controls show the test can see a change:
//!   a twin given the seat's own hand swapped against its own library, and a
//!   clairvoyant tree (`clair-...-peek`, which reads the true store) given
//!   `P+`; each must move at least one answer.
//! - **Replay.** The same game is recorded; each seat is then replayed alone,
//!   the other three seats being `gx_policy::Replay` of their recorded
//!   answers, and its answers must be the recorded ones.
//! - **Order.** At a searched root of seat 1, a fresh searcher of seat 1's
//!   settings returns the same `Outcome` before and after a searcher of seat
//!   0's settings ran at seat 0's root, and the other way round: searchers
//!   share no state but the read-only program and card facts.
//!
//! - **Recorded inputs.** At the searched points of a clairvoyant seat
//!   (`--train-record` writes the seat's own view, issue #5032), the hidden
//!   cards shuffled (`P+`) change no encoded cell; the seat's own cards
//!   swapped change some (the control).
//!
//! The card data must be present: a run without it fails, never skips.

gx_alloc::install!();

#[path = "seat_fair/edit.rs"]
mod edit;

use gx_core::control::Decision;
use gx_policy::seed::decision_seed;
use gx_policy::{Ctx as PolCtx, Hbot, Policies, Policy, Replay, WithFacts};
use gx_run::pair::arm::{self, Arm, Pos};
use gx_run::pair::game::{self, Dv, Live, N, St, Tables};
use gx_run::pair::search_arm::{self, Kind, Walk};
use gx_search::sim::walk::searched;
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree;
use gx_state::scratch::n4::Scratch;
use gx_view::derive::Buffer;

/// The game seed every test plays.
const SEED: u64 = 0x5ea7_fa17;
/// Decisions a game plays at most: past the opening turns, where the searched
/// points begin to hold spells, combat and targets.
const CAP: u64 = 2000;
/// Four search seats of four settings: the default tree (`hbot` walk, stack
/// settle), a tree with a transposition table, skipped passes, the
/// `heuristic` walk and no settle, the flat strategy, and a tree with opponent
/// nodes, payment plans and held worlds.
const SEATS: [&str; N] = [
    "search-tree-6",
    "search-tree-6-tt-skip-nosettle-heuristic",
    "search-flat-6",
    "search-tree-6-opp2-pay3-hbot-held2-wseed",
];
/// The clairvoyant control: seat 0's tree, reading the true store. It searches
/// deeper than the seat: with the default base prior (D31) six simulations
/// mostly follow the base answer, which reads no hidden card, so a peek that
/// shallow moves nothing and the control would show nothing.
const CLAIR: &str = "clair-tree-24-peek";

fn tables() -> Tables {
    game::fixed().unwrap_or_else(|e| panic!("{e}"))
}

fn seat_arm<'p>(t: &'p Tables, name: &str) -> Box<dyn Arm + 'p> {
    arm::arm(&Policies::builtin(), name, &t.book, &t.facts).unwrap_or_else(|e| panic!("{e}"))
}

/// The policy context the harness asks the posed decision's seat with.
fn ctx(live: &Live, seed: u64) -> PolCtx {
    let seat = live.dec.answerer;
    let ordinal = live.ordinal[usize::from(seat)];
    PolCtx {
        seed: decision_seed(seed, seat, u64::from(ordinal)),
        seat,
        ordinal,
        turn: live.g.turn_plan.turn_no,
    }
}

/// What a twin answers from: its own store, `derived` and `Scratch`.
struct Copy {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl Copy {
    fn new() -> Self {
        Copy {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }

    /// `a`'s answer at the posed decision, asked from a copy of the true store
    /// that `edit` changed, with zeroed buffers.
    fn ask(
        &mut self,
        t: &Tables,
        live: &Live,
        codes: &[u32],
        a: &mut dyn Arm,
        edit: impl FnOnce(&mut St),
    ) -> u16 {
        *self.g = *live.g;
        edit(&mut self.g);
        *self.d = Dv::ZERO;
        *self.x = Scratch::ZERO;
        let mut pos = Pos {
            g: &mut self.g,
            d: &mut self.d,
            x: &mut self.x,
            program: &t.book,
            facts: Some(&t.facts),
        };
        a.answer(&mut pos, &live.dec, codes, &ctx(live, SEED))
    }
}

/// A seat that answers from its recorded answers, through `Replay`.
struct Replayed<'a>(Replay<'a>);

impl Arm for Replayed<'_> {
    fn name(&self) -> &str {
        "replay"
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        self.0.reset(seed, seat);
    }
    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        pos.ask(&mut self.0, false, dec, codes, cx)
    }
}

/// A searched root of one seat, kept for the order test.
struct Kept {
    g: Box<St>,
    d: Box<Dv>,
    dec: Decision,
    codes: Vec<u32>,
    prev: Option<Decision>,
    seed: u64,
}

/// What a recorded game left: each seat's answers, and the first [`KEPT`]
/// searched points of seats 0 and 1 past the opening.
struct Recorded {
    answers: [Vec<u16>; N],
    decisions: u64,
    kept: [Vec<Kept>; 2],
}

/// Searched points kept per seat for the order test.
const KEPT: usize = 4;

/// Plays `SEED`'s game with `arms` to its end or `CAP`, recording every answer.
fn record(t: &Tables, arms: &mut [Box<dyn Arm + '_>; N]) -> Recorded {
    for (s, a) in arms.iter_mut().enumerate() {
        a.reset(SEED, s as u8);
    }
    let mut live = Live::begin(t, SEED).unwrap_or_else(|e| panic!("{e}"));
    let mut rec = Recorded {
        answers: Default::default(),
        decisions: 0,
        kept: [Vec::new(), Vec::new()],
    };
    let mut prev: [Option<Decision>; N] = [None; N];
    while live.decisions < CAP {
        let codes = live.codes(t);
        assert!(!codes.is_empty(), "no legal answer at {}", live.decisions);
        let seat = usize::from(live.dec.answerer);
        let p = prev[seat].map(|p| (p.kind, p.answerer, p.frame));
        if let Some(k) = rec.kept.get_mut(seat)
            && k.len() < KEPT
            && live.decisions >= CAP / 3
            && searched(&live.dec, p)
        {
            let f = live.fork();
            k.push(Kept {
                g: f.g,
                d: f.d,
                dec: live.dec,
                codes: codes.clone(),
                prev: prev[seat],
                seed: ctx(&live, SEED).seed,
            });
        }
        let i = live.ask(t, SEED, &mut *arms[seat], &codes);
        rec.answers[seat].push(i);
        prev[seat] = Some(live.dec);
        if !live.apply(t, i).unwrap_or_else(|e| panic!("{e}")) {
            break;
        }
    }
    rec.decisions = live.decisions;
    rec
}

/// Fresh arms called `names`, each reset for its seat.
fn twins<'p>(t: &'p Tables, names: [&str; N]) -> Vec<Box<dyn Arm + 'p>> {
    let mut out: Vec<_> = names.iter().map(|n| seat_arm(t, n)).collect();
    for (s, a) in out.iter_mut().enumerate() {
        a.reset(SEED, s as u8);
    }
    out
}

#[test]
fn what_a_search_seat_cannot_see_cannot_change_its_answers() {
    let t = tables();
    let mut arms = twins(&t, SEATS);
    let mut hidden = twins(&t, SEATS);
    // The controls: each stops at its first moved answer.
    let mut known = twins(&t, SEATS);
    let (mut clair, mut clair_plus) = (seat_arm(&t, CLAIR), seat_arm(&t, CLAIR));
    clair.reset(SEED, 0);
    clair_plus.reset(SEED, 0);
    let (mut known_at, mut clair_at): ([Option<u64>; N], Option<u64>) = ([None; N], None);
    let (mut asked, mut points) = ([0u32; N], [0u32; N]);
    let mut prev: [Option<Decision>; N] = [None; N];
    let mut c = Copy::new();
    let mut live = Live::begin(&t, SEED).unwrap_or_else(|e| panic!("{e}"));
    while live.decisions < CAP {
        let codes = live.codes(&t);
        assert!(!codes.is_empty(), "no legal answer at {}", live.decisions);
        let (seat, n) = (live.dec.answerer, live.decisions);
        let s = usize::from(seat);
        let p = prev[s].map(|p| (p.kind, p.answerer, p.frame));
        points[s] += u32::from(searched(&live.dec, p));
        prev[s] = Some(live.dec);
        asked[s] += 1;
        // Every twin answers from a copy taken before the seat is asked.
        let want = c.ask(&t, &live, &codes, &mut *hidden[s], |g| {
            edit::plus(g, seat, n)
        });
        let seen = known_at[s]
            .is_none()
            .then(|| c.ask(&t, &live, &codes, &mut *known[s], |g| edit::known(g, seat)));
        let peek = (seat == 0 && clair_at.is_none()).then(|| {
            let truth = c.ask(&t, &live, &codes, &mut *clair, |_| ());
            (
                truth,
                c.ask(&t, &live, &codes, &mut *clair_plus, |g| {
                    edit::plus(g, seat, n)
                }),
            )
        });
        let i = live.ask(&t, SEED, &mut *arms[s], &codes);
        assert_eq!(
            want,
            i,
            "seat {seat} ({}), decision {n} ({:?}, {} listed): the answer moved with what the \
             seat cannot see",
            SEATS[s],
            live.dec.kind,
            codes.len()
        );
        if seen.is_some_and(|k| k != i) {
            known_at[s] = Some(n);
        }
        if peek.is_some_and(|(a, b)| a != b) {
            clair_at = Some(n);
        }
        if !live.apply(&t, i).unwrap_or_else(|e| panic!("{e}")) {
            break;
        }
    }
    eprintln!(
        "seat_fair: {} decisions answered again under P+ (per seat {asked:?}, searched points \
         {points:?}), 0 moved; the known control first moved at decision {known_at:?}, the \
         clairvoyant control at {clair_at:?}",
        live.decisions
    );
    assert!(
        known_at.iter().any(Option::is_some),
        "the known control never moved an answer: the test cannot see a change"
    );
    assert!(
        clair_at.is_some(),
        "the clairvoyant control never moved an answer under P+: the edit reaches no search"
    );
}

#[test]
fn a_search_seat_answers_alike_when_replayed_alone() {
    let t = tables();
    let mut arms: [Box<dyn Arm + '_>; N] = core::array::from_fn(|s| seat_arm(&t, SEATS[s]));
    let rec = record(&t, &mut arms);
    for (s, name) in SEATS.into_iter().enumerate() {
        let mut again: [Box<dyn Arm + '_>; N] = core::array::from_fn(|o| {
            if o == s {
                seat_arm(&t, name)
            } else {
                Box::new(Replayed(Replay::new(&rec.answers[o]))) as Box<dyn Arm + '_>
            }
        });
        let alone = record(&t, &mut again);
        let (a, b) = (&rec.answers[s], &alone.answers[s]);
        let at = a.iter().zip(b).position(|(x, y)| x != y);
        assert!(
            at.is_none() && a.len() == b.len() && alone.decisions == rec.decisions,
            "seat {s} ({name}): its answer {at:?} moved when the other seats did not search"
        );
    }
    eprintln!(
        "seat_fair: replay: {} decisions, each seat's answers {:?} unchanged alone",
        rec.decisions,
        rec.answers.iter().map(Vec::len).collect::<Vec<_>>()
    );
}

/// A fresh searcher of `name`'s settings, run once at `k`.
fn outcome(t: &Tables, name: &str, k: &Kept) -> tree::Outcome {
    let (kind, cfg, walk) = search_arm::spec(name)
        .and_then(Result::ok)
        .unwrap_or_else(|| panic!("{name}: no tree arm"));
    assert_eq!(kind, Kind::Tree, "{name}");
    let root = Root::new(&k.g, &k.d, &t.book, k.dec, &k.codes).after(k.prev.as_ref());
    let cx = SearchCtx { seed: k.seed };
    fn run<P: Policy + Clone>(
        mut s: tree::Searcher<'_, P>,
        cfg: &Config,
        root: &Root<'_>,
        cx: &SearchCtx,
    ) -> tree::Outcome {
        if cfg.tt {
            s.tt_reserve(4096);
        }
        s.run(root, cx, cfg, &mut Never)
    }
    match walk {
        Walk::Heuristic => run(tree::Searcher::new(&t.book), &cfg, &root, &cx),
        Walk::Hbot => {
            let pol = WithFacts::new(Hbot::new(), &t.facts);
            run(tree::Searcher::with_policy(&t.book, pol), &cfg, &root, &cx)
        }
    }
}

#[test]
fn a_seats_outcome_does_not_depend_on_another_seat_searching_first() {
    let t = tables();
    let mut arms: [Box<dyn Arm + '_>; N] = core::array::from_fn(|s| seat_arm(&t, SEATS[s]));
    let rec = record(&t, &mut arms);
    // A searched point the searcher still declines (a skipped pass) has no
    // simulations to compare: the first one with some is kept.
    let first = |seat: usize| {
        rec.kept[seat]
            .iter()
            .find(|k| outcome(&t, SEATS[seat], k).sims > 0)
            .unwrap_or_else(|| panic!("seat {seat}: no searched point past decision {}", CAP / 3))
    };
    let k1 = first(1);
    let one_before = outcome(&t, SEATS[1], k1);
    let k0 = first(0);
    let zero_before = outcome(&t, SEATS[0], k0);
    let one_after = outcome(&t, SEATS[1], k1);
    let zero_after = outcome(&t, SEATS[0], k0);
    assert_eq!(
        one_before, one_after,
        "seat 1's outcome moved after seat 0 searched"
    );
    assert_eq!(
        zero_before, zero_after,
        "seat 0's outcome moved after seat 1 searched"
    );
}

/// `seat`'s `rows/2` inputs over `g`, from `derived` rebuilt on the store as it is.
fn encoded(t: &Tables, g: &St, seat: u8) -> (Vec<i32>, Vec<u16>) {
    let reg = gx_encode::registry::Registry::builtin();
    let Some(gx_encode::registry::Entry::Seat(e)) = reg.lookup("rows/2") else {
        panic!("rows/2 is a seat encoder");
    };
    let (mut g, mut dv, mut x) = (Box::new(*g), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    let program: &dyn gx_view::ce::part::Program = &t.book;
    gx_view::chars::pull(&*g, &mut *dv, &program, &mut *x).unwrap_or_else(|_| panic!("chars"));
    let s = e.schema();
    let (mut cells, mut rows) = (vec![0; s.cells()], vec![0; s.blocks.len()]);
    let board = gx_encode::view::Board::new(&mut *g, Some(dv.view()));
    let v = gx_encode::view::SeatView::new(board, seat).with_facts(&t.facts);
    let mut out = gx_encode::encoder::Out {
        cells: &mut cells,
        rows: &mut rows,
    };
    e.encode(&v, &mut out).unwrap_or_else(|_| panic!("encode"));
    (cells, rows)
}

#[test]
fn the_inputs_recorded_at_a_clairvoyant_seats_positions_do_not_see_the_hidden_cards() {
    let t = tables();
    let mut arms: [Box<dyn Arm + '_>; N] =
        core::array::from_fn(|s| seat_arm(&t, if s == 0 { CLAIR } else { "hbot" }));
    let rec = record(&t, &mut arms);
    assert!(!rec.kept[0].is_empty(), "no searched point of the clairvoyant seat");
    let mut moved = false;
    for (i, k) in rec.kept[0].iter().enumerate() {
        let truth = encoded(&t, &k.g, 0);
        let mut p = *k.g;
        edit::plus(&mut p, 0, i as u64);
        assert_eq!(truth, encoded(&t, &p, 0), "point {i}: the shuffle changed an input");
        let mut own = *k.g;
        edit::known(&mut own, 0);
        moved |= truth != encoded(&t, &own, 0);
    }
    assert!(moved, "the control never moved an input: the test cannot see a change");
}
