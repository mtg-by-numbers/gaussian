//! The search seat (`policy = "search"`): at a searched point
//! (`gx_search::sim::walk::searched`) it runs `gx-search` from the live
//! position with its `[seat.search]` settings and plays the search's choice.
//! Every other decision of the seat is the run's engine policy's (the one
//! the other seats play, `commander` when every seat searches), as is the
//! base macro of a declaration.
//!
//! The search's own simulations walk with `gx_policy::Heuristic` (D-SR4). The
//! tree keeps the macro variant it chose at a declaration's first decision
//! and plays the declaration's later decisions with `macro_step`, as the
//! paired harness's search arm does (`gx-search/examples/pair/search_arm.rs`).
//!
//! A search's seed is `decision_seed(game seed, seat, ordinal)` over the
//! seat's own decisions (`docs/seeding.md`), so a game stays a function of
//! its seed and settings at any worker count. A searcher is built per
//! searched decision: it borrows the game's program, which the step after it
//! takes mutably.

use gx_bench::transition::n4::RealWorld;
use gx_core::control::{Decision, Outcome};
use gx_policy::seed::decision_seed;
use gx_search::sim::walk::searched;
use gx_search::sim::{Never, Root, SearchCtx, flat};
use gx_search::tree;
use gx_search::tree::macros::{NO_STEP, Variant, declaration, macro_step};
use gx_state::journal::{Full, NoJournal};

use super::search::{Search, Strategy};

/// What a search seat keeps over one game.
#[derive(Clone, Copy, Debug, Default)]
pub struct Memory {
    /// The seat's last decision.
    prev: Option<Decision>,
    /// The macro variant of the declaration in progress, if the tree chose one.
    decl: Option<Variant>,
    /// The seat's decisions so far: the decision seed's ordinal.
    ord: u64,
}

/// Whether `d` continues the declaration `prev` was part of.
fn continues(d: &Decision, prev: Option<&Decision>) -> bool {
    declaration(d)
        && prev.is_some_and(|p| (p.kind, p.answerer, p.frame) == (d.kind, d.answerer, d.frame))
}

/// The code index the seat plays at `d`, or `None` for the engine policy's.
fn choose(w: &mut RealWorld, d: &Decision, s: &Search, m: &mut Memory, seed: u64) -> Option<u16> {
    let mut codes = [0u32; 512];
    let (g, dv, program, n) = w.posed(d, &mut codes);
    let codes = &codes[..n];
    if s.strategy == Strategy::Tree && continues(d, m.prev.as_ref()) {
        return match m.decl {
            Some(Variant::Base) | None => None,
            Some(v) => Some(macro_step(v, g, d, codes, NO_STEP)).filter(|&i| i != NO_STEP),
        };
    }
    m.decl = None;
    if !searched(d, m.prev.map(|p| (p.kind, p.answerer, p.frame))) {
        return None;
    }
    let cx = SearchCtx {
        seed: decision_seed(seed, d.answerer, m.ord),
    };
    let root = Root::new(g, dv, program, *d, codes);
    match s.strategy {
        Strategy::Flat => {
            let o = flat::Searcher::new(program).run(&root, &cx, &s.config, &mut Never);
            Some(o.choice)
        }
        Strategy::Tree => {
            let root = root.after(m.prev.as_ref());
            let o = tree::Searcher::new(program).run(&root, &cx, &s.config, &mut Never);
            if declaration(d) && o.searched {
                m.decl = o.variant;
            }
            Some(o.choice)
        }
    }
}

/// Answers `d` for a search seat and steps to the next outcome.
pub fn play(
    w: &mut RealWorld,
    d: &Decision,
    s: &Search,
    m: &mut Memory,
    seed: u64,
) -> Result<Outcome, String> {
    let i = choose(w, d, s, m, seed);
    m.prev = Some(*d);
    m.ord += 1;
    let recorded = w.reach.is_some();
    match (i, recorded) {
        (Some(i), true) => w.play_at::<Full>(d, i),
        (Some(i), false) => w.play_at::<NoJournal>(d, i),
        (None, true) => w.play_j::<Full>(d),
        (None, false) => w.play_j::<NoJournal>(d),
    }
    .map_err(|e| format!("{e:?}"))
}
