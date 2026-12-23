//! The search seat (`policy = "search"`): at a searched point
//! (`gx_search::sim::walk::searched`) it runs `gx-search` from the live
//! position with its `[seat.search]` settings and plays the search's choice.
//! Every other decision of the seat is the run's engine policy's (the one
//! the other seats play, `commander` when every seat searches), as is the
//! base macro of a declaration.
//!
//! The tree's simulations walk with `hbot` and the run's card facts (`walk`,
//! D26), or with `gx_policy::Heuristic` (`walk = "heuristic"`, D-SR4); the flat
//! strategy always walks with the heuristic. The
//! tree keeps the macro variant it chose at a declaration's first decision
//! and plays the declaration's later decisions with `macro_step`, as the
//! paired harness's search arm does (`gx-run/src/pair/search_arm.rs`).
//!
//! A search's seed is `decision_seed(game seed, seat, ordinal)` over the
//! seat's own decisions (`docs/seeding.md`), so a game stays a function of
//! its seed and settings at any worker count. A searcher is built per
//! searched decision: it borrows the game's program, which the step after it
//! takes mutably.

use gx_bench::transition::n4::RealWorld;
use std::sync::atomic::{AtomicU64, Ordering};

use gx_core::control::{Decision, Outcome};
use gx_core::legal::{self, class, class_of};
use gx_encode::facts::CardFacts;
use gx_policy::repeat::TurnHistory;
use gx_policy::seed::decision_seed;
use gx_policy::{Hbot, WithFacts};
use gx_search::determinise::St;
use gx_search::sim::walk::searched;
use gx_search::sim::{Root, SearchCtx, flat};
use gx_search::tree;
use gx_search::tree::follow::{Follow, Live};
use gx_search::tree::macros::{NO_STEP, Variant, declaration, macro_step, needs_base};
use gx_state::journal::{Full, NoJournal};

use super::live;
use super::search::{Search, Strategy, Walk};

/// What a search seat keeps over one game.
#[derive(Clone, Copy, Debug)]
pub struct Memory {
    /// The seat's last decision.
    prev: Option<Decision>,
    /// The macro variant of the declaration in progress, if the tree chose one.
    decl: Option<Variant>,
    /// The seat's decisions so far: the decision seed's ordinal.
    ord: u64,
    /// The payment plan the tree chose, being played (CR 605.3a, 601.2g-h).
    follow: Follow,
    /// The seat's turn history: an action that led back to a position seen
    /// this turn is not searched again there (CR 732.2a, 104.4b; #6578).
    seen: TurnHistory,
}

impl Default for Memory {
    fn default() -> Self {
        Memory {
            prev: None,
            decl: None,
            ord: 0,
            follow: Follow::NONE,
            seen: TurnHistory::NEW,
        }
    }
}

// Process-wide counts over every search seat of the run, for the end-of-run line.
static PLAN_SEATS: AtomicU64 = AtomicU64::new(0);
static CHOSE_PLAN: AtomicU64 = AtomicU64::new(0);
static PLAYED_PLAN: AtomicU64 = AtomicU64::new(0);
static DROPPED_PLAN: AtomicU64 = AtomicU64::new(0);

/// The run's payment-plan line, when a search seat searched plans.
pub fn plans_line() -> Option<String> {
    (PLAN_SEATS.load(Ordering::Relaxed) > 0).then(|| {
        format!(
            "payment plans: chosen {} followed {} dropped {}",
            CHOSE_PLAN.load(Ordering::Relaxed),
            PLAYED_PLAN.load(Ordering::Relaxed),
            DROPPED_PLAN.load(Ordering::Relaxed)
        )
    })
}

/// The held plan's next code index at `d`, counting what the step reported.
/// The step reads a copy of the store (it takes it by `&mut`; the game's own
/// is only borrowed here), so the live game is untouched.
fn follow_step(f: &mut Follow, g: &St, d: &Decision, codes: &[u32]) -> Option<u16> {
    let mut copy = Box::new(*g);
    let (step, live) = f.next(&mut copy, d, codes);
    count_live(live);
    step
}

/// Counts what a followed plan step reported.
fn count_live(live: Option<Live>) {
    match live {
        Some(Live::Dropped) => DROPPED_PLAN.fetch_add(1, Ordering::Relaxed),
        Some(_) => PLAYED_PLAN.fetch_add(1, Ordering::Relaxed),
        None => 0,
    };
}

/// Whether `d` continues the declaration `prev` was part of.
fn continues(d: &Decision, prev: Option<&Decision>) -> bool {
    declaration(d)
        && prev.is_some_and(|p| (p.kind, p.answerer, p.frame) == (d.kind, d.answerer, d.frame))
}

/// The code index the seat plays at `d`, or `None` for the engine policy's.
fn choose(
    w: &mut RealWorld,
    d: &Decision,
    s: &Search,
    m: &mut Memory,
    seed: u64,
    facts: Option<&CardFacts>,
) -> Option<u16> {
    let mut codes = [0u32; 512];
    let (g, dv, program, n) = w.posed(d, &mut codes);
    let codes = &codes[..n];
    if s.strategy == Strategy::Tree && continues(d, m.prev.as_ref()) {
        return match m.decl {
            Some(Variant::Base) | None => None,
            // An attack-focus variant moves the base's attack: the seat's own
            // answer stands (the engine policy keeps no peekable base here).
            Some(v) if needs_base(v) => None,
            Some(v) => Some(macro_step(v, g, d, codes, NO_STEP)).filter(|&i| i != NO_STEP),
        };
    }
    m.decl = None;
    if m.follow.holds() {
        let step = follow_step(&mut m.follow, g, d, codes);
        if step.is_some() {
            return step;
        }
    }
    if !searched(d, m.prev.map(|p| (p.kind, p.answerer, p.frame))) {
        return None;
    }
    let cx = SearchCtx {
        seed: decision_seed(seed, d.answerer, m.ord),
    };
    let root = Root::new(g, dv, program, *d, codes);
    let mut stop = live::sims(s.config.sims);
    match s.strategy {
        Strategy::Flat => {
            let mut t = flat::Searcher::new(program)
                .with_eval(s.eval.resolve())
                .guarded_by(d.answerer, m.seen);
            let o = t.run(&root, &cx, &s.config, &mut stop);
            m.seen = t.history(d.answerer);
            Some(o.choice)
        }
        Strategy::Tree => {
            let root = root.after(m.prev.as_ref());
            let o = match (s.walk, facts) {
                (Walk::Hbot, Some(f)) => {
                    // Boxed: it carries five copies of the walk policy.
                    let pol = WithFacts::new(Hbot::new(), f);
                    let mut t = Box::new(
                        tree::Searcher::with_policy(program, pol)
                            .with_eval(s.eval.resolve())
                            .guarded_by(d.answerer, m.seen),
                    );
                    let o = t.run(&root, &cx, &s.config, &mut stop);
                    m.seen = t.history(d.answerer);
                    o
                }
                _ => {
                    let mut t = tree::Searcher::new(program)
                        .with_eval(s.eval.resolve())
                        .guarded_by(d.answerer, m.seen);
                    let o = t.run(&root, &cx, &s.config, &mut stop);
                    m.seen = t.history(d.answerer);
                    o
                }
            };
            if declaration(d) && o.searched {
                m.decl = o.variant;
            }
            if s.config.payment_plans > 1 {
                PLAN_SEATS.fetch_add(1, Ordering::Relaxed);
            }
            m.follow = Follow::start(&o, d);
            if m.follow.holds() {
                CHOSE_PLAN.fetch_add(1, Ordering::Relaxed);
                let step = follow_step(&mut m.follow, g, d, codes);
                if step.is_some() {
                    return step;
                }
            }
            Some(o.choice)
        }
    }
}

/// Counts the cast a driver's own index `i` plays at `d`, before the apply
/// (CR 601.2a; CR 903.8 for a commander). The bench world counts only inside
/// its own policy, so a seat that answers for itself (a registry bot, a
/// searched decision) goes through here. An attempt counts, as in the
/// world: a cast the engine rolls back was still attempted. Call it only
/// where `play_at` follows; `play_j` counts its own choices.
pub fn count_cast(w: &mut RealWorld, d: &Decision, i: u16) {
    let mut codes = [0u32; 512];
    let (g, _, _, n) = w.posed(d, &mut codes);
    let Some(&c) = codes[..n].get(usize::from(i)) else {
        return;
    };
    if class_of(c) != class::CAST {
        return;
    }
    // The commander test takes the store by `&mut`: read a copy of it.
    let commander = match legal::operand::decode(c) {
        legal::operand::Action::Cast { slot, .. } => {
            gx_core::control::commander::from_command(&mut *Box::new(*g), d.seat, slot)
        }
        _ => false,
    };
    w.stats.casts += 1;
    if commander {
        w.cmdr.commander_casts += 1;
    }
}

/// Answers `d` for a search seat and steps to the next outcome.
pub fn play(
    w: &mut RealWorld,
    d: &Decision,
    s: &Search,
    m: &mut Memory,
    seed: u64,
    facts: Option<&CardFacts>,
) -> Result<Outcome, String> {
    if s.strategy == Strategy::Tree && s.walk == Walk::Hbot && facts.is_none() {
        return Err("a search seat that walks with hbot has no card facts".into());
    }
    let i = choose(w, d, s, m, seed, facts);
    live::answered(d);
    m.prev = Some(*d);
    m.ord += 1;
    let recorded = w.reach.is_some();
    if let Some(i) = i {
        count_cast(w, d, i);
    }
    match (i, recorded) {
        (Some(i), true) => w.play_at::<Full>(d, i),
        (Some(i), false) => w.play_at::<NoJournal>(d, i),
        (None, true) => w.play_j::<Full>(d),
        (None, false) => w.play_j::<NoJournal>(d),
    }
    .map_err(|e| format!("{e:?}"))
}
