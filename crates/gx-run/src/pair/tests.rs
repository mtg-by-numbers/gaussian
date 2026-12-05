//! Game-level tests of the pair harness's two card-facts seams (SRCH-WALK1b).
//!
//! Each plays short fixed-seed games over the fixed decks and compares the
//! seats' answers, decision by decision, between two runs that differ only in
//! the seam under test:
//!
//! - the seat's `Pos::ask` must hand the run's card facts to the policy, so an
//!   `hbot` seat that is given them answers differently, somewhere, from the
//!   same seat with the facts withheld;
//! - the `-hbot` tree must walk with `hbot` and its facts, so it answers
//!   differently from the heuristic-walk tree once the bases are pinned equal.

use std::cell::RefCell;
use std::rc::Rc;

use gx_core::control::Decision;
use gx_policy::Ctx as PolCtx;

use crate::pair::arm::{self, Arm, Bot, Pos};
use crate::pair::game::{self, Tables};
use gx_policy::Policies;

/// The decision cap of every game here.
const CAP: u64 = 400;
/// The tree's sims of every game here; small, so a game stays short.
const SIMS: u32 = 4;
/// The facts test's game seed.
const SEED: u64 = 1;
/// The seeds the walk test tries in order.
const SEEDS: core::ops::RangeInclusive<u64> = 1..=8;

/// One answered decision: the seat and its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Step {
    seat: u8,
    answer: u16,
}

/// Every answer of a game, in the order the game asked them.
type Log = Rc<RefCell<Vec<Step>>>;

/// An arm that records its inner arm's answers; with `facts` false it hides
/// the card facts from the inner arm.
struct Watch<'p> {
    inner: Box<dyn Arm + 'p>,
    seat: u8,
    facts: bool,
    log: Log,
    /// The two bases a walk could be compared on, asked at every decision.
    probes: Option<(Bot, Bot)>,
}

impl Arm for Watch<'_> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.inner.reset(seed, seat);
        if let Some((a, b)) = &mut self.probes {
            a.reset(seed, seat);
            b.reset(seed, seat);
        }
    }

    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        if !self.facts {
            pos.facts = None;
        }
        let pinned = match &mut self.probes {
            Some((hb, he)) => {
                let (a, b) = (
                    hb.answer(pos, dec, codes, cx),
                    he.answer(pos, dec, codes, cx),
                );
                (a != b).then_some(a)
            }
            None => None,
        };
        let answer = self.inner.answer(pos, dec, codes, cx);
        let answer = pinned.unwrap_or(answer);
        let seat = self.seat;
        self.log.borrow_mut().push(Step { seat, answer });
        answer
    }
}

/// Plays `seed` with every seat the arm `name`, up to `CAP` decisions, and
/// returns the game's answers in order.
fn play(t: &Tables, seed: u64, name: &str, facts: bool, probe: bool) -> Vec<Step> {
    let log = Log::default();
    let policies = Policies::builtin();
    let mut arms: Vec<Box<dyn Arm + '_>> = Vec::new();
    for seat in 0..4u8 {
        arms.push(Box::new(Watch {
            inner: arm::arm(&policies, name, &t.book, &t.facts).expect("the arm builds"),
            seat,
            facts,
            log: Rc::clone(&log),
            probes: probe.then(|| {
                (
                    Bot::of(&policies, "hbot").expect("hbot is registered"),
                    Bot::of(&policies, "heuristic").expect("heuristic is registered"),
                )
            }),
        }));
    }
    let mut arms: [Box<dyn Arm + '_>; 4] = arms.try_into().ok().expect("four arms");
    game::play(t, seed, &mut arms, CAP).expect("the game plays");
    log.borrow().clone()
}

fn tables() -> Tables {
    game::fixed().expect("the pinned card release is present")
}

/// M1: `Pos::ask` attaches the run's card facts. With `hbot` at every seat, a
/// game that reaches `Pos::ask` as is must differ from the same game with the
/// facts withheld.
#[test]
fn pos_ask_hands_hbot_its_card_facts() {
    let t = tables();
    let with = play(&t, SEED, "hbot", true, false);
    let without = play(&t, SEED, "hbot", false, false);
    assert_ne!(
        with, without,
        "hbot answered the same with and without facts"
    );
}

/// M2: the `-hbot` tree walks with `hbot` and its facts. Each seat's probe
/// pins the answer to `hbot`'s wherever the plain `hbot` and `heuristic` split,
/// in both runs, so the two trees' bases agree on every answer. What is left
/// to part them is the walk: some seed in the range must show it.
#[test]
fn hbot_tree_walks_with_hbot() {
    let t = tables();
    for seed in SEEDS {
        let plain = play(
            &t,
            seed,
            &format!("search-tree-{SIMS}-heuristic"),
            true,
            true,
        );
        let hbot = play(&t, seed, &format!("search-tree-{SIMS}-hbot"), true, true);
        if plain != hbot {
            return;
        }
    }
    panic!("the -hbot tree answered as the heuristic-walk tree at seeds {SEEDS:?}");
}
