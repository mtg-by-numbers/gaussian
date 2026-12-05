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

use gx_search::sim::flat;
use gx_search::sim::{Config, Never, Root, SearchCtx, Settle};
use gx_search::tree::Searcher;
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

/// Report only: each mode at 100 and 400 simulations over the fixture roots
/// and four seeds, next to the mode-off 1,600-simulation reference: how often
/// the choice agrees, the depth, the leaves on a stack, and what a settle
/// costs (decisions and turns per simulation).
///
/// By hand, like the other reports over 400-simulation runs: its cost belongs
/// to the report, not to the target every pull request pays for
/// (`cargo test --release -p gx-search --test tree settle_report -- --ignored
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
