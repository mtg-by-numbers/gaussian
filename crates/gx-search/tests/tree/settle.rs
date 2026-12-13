//! (o) leaf settle (`Config::leaf_settle`): a leaf scored where the walk
//! stopped (today), or after the base policy answers on through the stack or
//! the turn (audit F9).
//!
//! A walk stops at the next searched point, and after a cast its caster has
//! priority again (CR 117.3c), so the leaf used to be scored with the spell
//! still on the stack: the card gone from hand, the spell worth nothing. With
//! `Settle::Stack` the base policy answers every decision until a decision is
//! posed with an empty stack, the game ends or the walk cap is spent, so no
//! leaf is scored on a stack except one the cap caught. `Settle::Turn` is the
//! same until the turn number changes.
//!
//! Nothing settles with the mode off: `settled` stays zero and the run is
//! repeatable. `Config::DEFAULT` settles (SRCH-FLIP2).
//!
//! `Settle::Turns(N)`, the turn horizon (evalmix C07), answers until N turn
//! boundaries are crossed, under `Config::settle_cap` decisions a boundary;
//! `settle_cap` moves no other mode.

use std::cell::Cell;

use gx_encode::{Pending, SeatView};
use gx_policy::{Ctx, Heuristic, Info, Policy};
use gx_search::seat::root::{Lists, SeatRoot};
use gx_search::sim::walk::{self, At};
use gx_search::sim::world::World;
use gx_search::sim::{Config, Never, Root, SEATS, SearchCtx, Settle, flat};
use gx_search::tree::Searcher;
use gx_state::play::scratch::Scratch;
use gx_view::ce::part::Program;

use super::{SEED, outcome, roots};

/// `Config` at `sims` simulations with `leaf_settle` `mode`.
fn cfg(sims: u32, mode: Settle) -> Config {
    Config {
        sims,
        leaf_settle: mode,
        ..Config::DEFAULT
    }
}

/// One flat-strategy outcome at `cfg`.
fn flat_outcome(
    s: &mut flat::Searcher<'_>,
    r: &roots::Root,
    program: &dyn Program,
    seed: u64,
    cfg: &Config,
) -> flat::Outcome {
    let root = Root::new(&r.g, &r.d, program, r.dec, &r.codes);
    s.run(&root, &SearchCtx { seed }, cfg, &mut Never)
}

/// With `Settle::Stack`, no leaf is scored on a stack (a leaf the cap caught is
/// counted on its own); with the mode off, leaves are. Tree and flat alike.
#[test]
fn stack_settle_scores_no_leaf_on_a_stack() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tree = Searcher::new(fx.program());
    let mut fl = flat::Searcher::new(fx.program());
    let (mut none_stack, mut none_leaves) = (0u64, 0u64);
    let (mut tree_stack, mut tree_capped, mut tree_settled) = (0u32, 0u32, 0u64);
    let (mut flat_stack, mut flat_capped, mut flat_settled) = (0u32, 0u32, 0u64);
    for (i, r) in fx.all().enumerate() {
        let o = outcome(&mut tree, r, fx.program(), SEED, &cfg(100, Settle::None));
        none_stack += u64::from(o.leaf_stack);
        none_leaves += u64::from(o.scored);

        let s = outcome(&mut tree, r, fx.program(), SEED, &cfg(100, Settle::Stack));
        assert!(
            s.leaf_stack <= s.capped,
            "root {i} ({}): {} leaves on a stack, {} at the cap: {s:?}",
            r.label,
            s.leaf_stack,
            s.capped
        );
        if s.capped == 0 {
            assert_eq!(
                s.leaf_stack, 0,
                "root {i} ({}): a leaf scored on a stack after the settle: {s:?}",
                r.label
            );
        }
        tree_stack += s.leaf_stack;
        tree_capped += s.capped;
        tree_settled += s.settled;

        let f = flat_outcome(&mut fl, r, fx.program(), SEED, &cfg(100, Settle::Stack));
        assert!(
            f.leaf_stack <= f.capped,
            "root {i} ({}): flat: {} leaves on a stack, {} at the cap: {f:?}",
            r.label,
            f.leaf_stack,
            f.capped
        );
        if f.capped == 0 {
            assert_eq!(
                f.leaf_stack, 0,
                "root {i} ({}): flat: a leaf scored on a stack after the settle: {f:?}",
                r.label
            );
        }
        flat_stack += f.leaf_stack;
        flat_capped += f.capped;
        flat_settled += f.settled;
    }
    assert!(
        none_stack > 0,
        "no leaf was scored on a stack with the mode off: the test proves nothing"
    );
    assert!(
        tree_settled > 0 && flat_settled > 0,
        "no settle answered a decision: tree {tree_settled}, flat {flat_settled}"
    );
    eprintln!(
        "settle: (o) mode off: {none_stack} of {none_leaves} leaves on a stack; stack mode: \
         tree {tree_stack} ({tree_capped} at the cap, {tree_settled} decisions settled), \
         flat {flat_stack} ({flat_capped} at the cap, {flat_settled} settled)"
    );
}

/// With the mode off nothing settles: `settled` is zero, tree and flat. The
/// default is the stack mode since SRCH-FLIP2, so the off arm is spelled out.
#[test]
fn settle_none_settles_nothing() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    assert_eq!(Config::DEFAULT.leaf_settle, Settle::Stack, "SRCH-FLIP2");
    let explicit = Config {
        sims: 48,
        leaf_settle: Settle::None,
        ..Config::DEFAULT
    };
    let today = explicit;
    let mut tree = Searcher::new(fx.program());
    let mut fl = flat::Searcher::new(fx.program());
    for (i, r) in fx.all().enumerate() {
        let a = outcome(&mut tree, r, fx.program(), SEED, &explicit);
        let b = outcome(&mut tree, r, fx.program(), SEED, &today);
        assert_eq!(a, b, "root {i} ({}): the mode off moved", r.label);
        assert_eq!(
            a.settled, 0,
            "root {i} ({}): a settle ran with it off",
            r.label
        );
        let fa = flat_outcome(&mut fl, r, fx.program(), SEED, &explicit);
        let fb = flat_outcome(&mut fl, r, fx.program(), SEED, &today);
        assert_eq!(fa, fb, "root {i} ({}): flat: the mode off moved", r.label);
        assert_eq!(fa.settled, 0, "root {i} ({}): flat: a settle ran", r.label);
    }
}

/// The heuristic, recording the lowest and highest turn it answers at.
struct Rec<'a> {
    h: Heuristic,
    turns: &'a Cell<(u32, u32)>,
}

impl Policy for Rec<'_> {
    fn info(&self) -> &'static Info {
        self.h.info()
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.h.reset(seed, seat);
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        let (lo, hi) = self.turns.get();
        self.turns.set((lo.min(cx.turn), hi.max(cx.turn)));
        self.h.choose(v, p, cx)
    }
}

/// C07: a `Turns(N)` settle from a root answers every decision of the root's
/// turn and the N - 1 after it, and stops at the first decision posed once N
/// boundaries are crossed (or at the game's end or its cap).
#[test]
fn turns_settle_crosses_exactly_n_boundaries() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut w = World::new();
    let (mut sr, mut x) = (SeatRoot::new(), Box::new(Scratch::ZERO));
    let mut crossed = [0u32; 2];
    for (i, r) in fx.all().enumerate() {
        // The settle plays in a copy of the root's seat root, the one copy of
        // a root a world may be (a refused one is still whole).
        let book = fx.program();
        let _ = sr.of((&r.g, &r.d), r.dec.answerer, Lists::Exact, &book, &mut x);
        for n in [1u8, 2] {
            w.copy(&sr);
            let seen = Cell::new((u32::MAX, 0));
            let mut pols: [Rec<'_>; SEATS] = core::array::from_fn(|seat| {
                let mut h = Heuristic::default();
                h.reset(SEED, seat as u8);
                Rec { h, turns: &seen }
            });
            let mode = Settle::Turns(n);
            let cap = cfg(1, mode).settle_budget(0);
            assert_eq!(cap, 160 * u32::from(n));
            let s = walk::settle(&mut w, &mut pols, fx.program(), SEED, r.dec, mode, cap);
            let (lo, hi) = seen.get();
            let at = format!("root {i} ({}), turns:{n}: {:?}", r.label, s.tallies);
            match s.at {
                At::Searched(_) => {
                    assert_eq!(s.tallies.turns, u32::from(n), "{at}");
                    assert_eq!(hi - lo, u32::from(n) - 1, "{at}: answered {lo}..={hi}");
                    crossed[usize::from(n) - 1] += 1;
                }
                At::Capped => assert_eq!(s.tallies.decisions, cap, "{at}"),
                At::Over | At::Stalled => assert!(s.tallies.turns <= u32::from(n), "{at}"),
            }
        }
    }
    eprintln!("settle: turns:1 and turns:2 settled at {crossed:?} of the roots");
    assert!(
        crossed[0] > 0 && crossed[1] > 0,
        "no root settled one and two turns out ({crossed:?}): the test proves nothing"
    );
}

/// C07: a `Turns(N)` settle answers at most `N * settle_cap` decisions, tree
/// and flat, and a small cap stops some.
#[test]
fn turns_settle_honours_settle_cap() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let c = Config {
        settle_cap: 2,
        ..cfg(16, Settle::Turns(8))
    };
    let mut tree = Searcher::new(fx.program());
    let mut fl = flat::Searcher::new(fx.program());
    let mut capped = 0u32;
    for (i, r) in fx.all().enumerate() {
        let o = outcome(&mut tree, r, fx.program(), SEED, &c);
        assert!(o.settled <= 16 * u64::from(o.sims), "root {i}: {o:?}");
        let f = flat_outcome(&mut fl, r, fx.program(), SEED, &c);
        assert!(f.settled <= 16 * u64::from(f.sims), "root {i}: flat: {f:?}");
        capped += o.capped + f.capped;
    }
    assert!(
        capped > 0,
        "no settle reached the cap: the test proves nothing"
    );
}

/// C07: `settle_cap` moves no other mode: `none`, `stack` and `turn` give the
/// same outcome at any cap, tree and flat.
#[test]
fn settle_cap_moves_no_other_mode() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tree = Searcher::new(fx.program());
    let mut fl = flat::Searcher::new(fx.program());
    for mode in [Settle::None, Settle::Stack, Settle::Turn] {
        let a = cfg(16, mode);
        let b = Config { settle_cap: 1, ..a };
        for (i, r) in fx.all().enumerate() {
            let p = fx.program();
            let at = format!("root {i} ({}), {mode:?}", r.label);
            assert_eq!(
                outcome(&mut tree, r, p, SEED, &a),
                outcome(&mut tree, r, p, SEED, &b),
                "{at}"
            );
            assert_eq!(
                flat_outcome(&mut fl, r, p, SEED, &a),
                flat_outcome(&mut fl, r, p, SEED, &b),
                "{at}"
            );
        }
    }
}

/// Report only: each mode at 100 and 400 simulations over the fixture roots
/// and four seeds, next to the mode-off 1,600-simulation reference: how often
/// the choice agrees, the depth, the leaves on a stack, and what a settle
/// costs (decisions and turns per simulation).
///
/// By hand, like the other reports over 400-simulation runs: its cost belongs
/// to the report, not to the target every pull request pays for
/// (`cargo test --release -p gx-search --test tests settle_report -- --ignored
/// --nocapture`).
#[test]
#[ignore = "report: run with --ignored --nocapture; the lane\'s PR body carries its table"]
fn settle_report() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let all: Vec<&roots::Root> = fx.all().collect();
    let mut tree = Searcher::new(fx.program());
    let mut reference: Vec<u16> = Vec::with_capacity(4 * all.len());
    for k in 0..4 {
        for r in &all {
            let o = outcome(
                &mut tree,
                r,
                fx.program(),
                SEED + k,
                &cfg(1600, Settle::None),
            );
            reference.push(o.choice);
        }
    }
    eprintln!(
        "settle: (o) report — mode  sims  agree  depth  on-stack  settled/sim  decisions/sim  turns/sim"
    );
    for mode in [Settle::None, Settle::Stack, Settle::Turn] {
        for sims in [100u32, 400] {
            let (mut agree, mut runs) = (0u32, 0u32);
            let (mut depth, mut stack) = (0u64, 0u64);
            let (mut settled, mut decisions, mut turns, mut scored) = (0u64, 0u64, 0u64, 0u64);
            for k in 0..4 {
                for (i, r) in all.iter().enumerate() {
                    let o = outcome(&mut tree, r, fx.program(), SEED + k, &cfg(sims, mode));
                    if o.choice == reference[k as usize * all.len() + i] {
                        agree += 1;
                    }
                    runs += 1;
                    depth += u64::from(o.max_depth);
                    stack += u64::from(o.leaf_stack);
                    settled += o.settled;
                    decisions += o.decisions;
                    turns += o.turns;
                    scored += u64::from(o.scored);
                }
            }
            let per = |x: u64| x as f64 / (scored.max(1) as f64);
            eprintln!(
                "settle: (o) {mode:?} {sims} {agree}/{runs} {:.1} {stack} {:.2} {:.2} {:.2}",
                depth as f64 / f64::from(runs),
                per(settled),
                per(decisions),
                per(turns)
            );
            assert!(runs > 0, "the report ran nothing");
        }
    }
}
