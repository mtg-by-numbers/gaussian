//! (t) A chosen payment plan is in the outcome, and a driver plays it through
//! `tree::follow` (SRCH-PAY2, #2192).
//!
//! - At `payment_plans: 3` an outcome that chose a plan edge says so
//!   (`Outcome::plan`), names the cast the plan pays for, and says how many
//!   plan edges the root listed (`Outcome::root_plans`).
//! - [`Follow`] answers a plan's sources (CR 605.3a: each is activated while
//!   its controller holds priority and does not pass it) and then the cast,
//!   whose mana step pays the locked total from the pool (CR 601.2g-h); mana
//!   left over floats until the step ends (CR 500.4).
//! - Any other decision drops the plan.
//! - At `payment_plans: 1` no outcome has a plan.

use gx_core::control::{Decision, DecisionKind, Outcome as Step};
use gx_core::legal::operand::{Action, decode};
use gx_search::sim::Config;
use gx_search::tree::Outcome;
use gx_search::tree::Searcher;
use gx_search::tree::follow::{Follow, Live};
use gx_search::tree::macros::Variant;
use gx_state::event::EmitStore;
use gx_state::play::scratch::Scratch;
use gx_state::play::store as lay;
use gx_state::zone;

use super::pay::{answer, plan_edges, plans_at, played_on, source_set};
use super::{GATE, SEED, outcome, roots};

/// The seeds a search runs at for the plan-chosen test.
const SEEDS: u64 = 16;
/// Simulations per search in that test.
const SIMS: u32 = 64;
/// The cast and its two plans are the root's only edges there: with the
/// default six, the other candidates take the visits and the cast's three
/// edges tie at four each (the base wins ties), so no search chose a plan in
/// 300 seeds. Pinned: the `played_on` root at seed `SEED + 1` is the first
/// (root, seed) that chooses a plan.
const CANDIDATES: u8 = 3;

/// (t) An outcome carries the plan its chosen edge stands for.
#[test]
fn a_chosen_plan_is_in_the_outcome_shard_f() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: SIMS,
        payment_plans: 3,
        candidates: CANDIDATES,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program()).with_eval(super::no_base_prior());
    let built = played_on(&fx);
    let (mut chose, mut listed) = (0, 0);
    for (i, r) in fx.all().chain(built.iter()).enumerate() {
        for seed in SEED..SEED + SEEDS {
            let o = outcome(&mut s, r, fx.program(), seed, &cfg);
            let edges = plan_edges(&o);
            assert_eq!(
                usize::from(o.root_plans),
                edges.len(),
                "root {i} ({}), seed {seed}: root_plans",
                r.label
            );
            listed += edges.len();
            assert_eq!(
                o.variant == Some(Variant::Plan),
                o.plan.is_some(),
                "root {i} ({}), seed {seed}: variant {:?}, plan {:?}",
                r.label,
                o.variant,
                o.plan
            );
            let Some(p) = o.plan else {
                continue;
            };
            chose += 1;
            assert_eq!(
                decode(r.codes[usize::from(o.choice)]),
                Action::Cast {
                    slot: p.cast.0,
                    face: p.cast.1,
                    mode: p.cast.2
                },
                "root {i} ({}), seed {seed}: the plan's cast is not the choice",
                r.label
            );
            assert!(
                edges.iter().any(|&(_, st)| st == p.state()),
                "root {i} ({}), seed {seed}: the plan is not one of the root's edges",
                r.label
            );
        }
    }
    let pinned = built.as_ref().expect("the played-on root");
    let o = outcome(&mut s, pinned, fx.program(), SEED + 1, &cfg);
    assert!(
        o.plan.is_some() && o.variant == Some(Variant::Plan),
        "the pinned (played-on root, SEED + 1) chose no plan: {o:?}"
    );
    assert!(listed > 0, "no root listed a plan edge");
    assert!(chose > 0, "no search chose a plan edge in {SEEDS} seeds");
}

/// (t) Following a plan taps its sources one by one, then casts.
#[test]
fn following_a_plan_taps_its_sources_then_casts() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let Some(r) = played_on(&fx) else {
        panic!("no played-on root with two plans");
    };
    let cfg = Config {
        sims: 8,
        payment_plans: 3,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program()).with_eval(super::no_base_prior());
    let base = outcome(&mut s, &r, fx.program(), SEED, &cfg).base;
    let plans = plans_at(&r, &fx, base, 3);
    let plan = *plans.as_slice().first().expect("a plan");
    let o = Outcome {
        plan: Some(plan),
        variant: Some(Variant::Plan),
        ..Outcome::default()
    };
    // A copy of the root's store: the live-game path, not a world.
    let (mut g, mut d) = (Box::new(*r.g), Box::new(*r.d));
    let mut x = Box::new(Scratch::ZERO);
    let mut buf = [0u32; 1024];
    let mut dec = r.dec;
    let mut n = roots::list_codes(&mut x, &mut g, &mut d, fx.program(), &dec, &mut buf);
    let tapped = |g: &mut gx_search::determinise::St| -> Vec<u16> {
        g.regions()
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.status & zone::status::TAPPED != 0 && zone::kind(s.zone, lay::N).is_public()
            })
            .filter_map(|(i, _)| u16::try_from(i).ok())
            .collect()
    };
    let before = tapped(&mut g);
    let mut f = Follow::start(&o, &dec);
    assert!(f.holds(), "a plan outcome at priority is not held");
    let (mut taps, mut live, mut cast) = (0, None, false);
    for _ in 0..32 {
        let (idx, l) = f.next(&mut g, &dec, &buf[..n]);
        let idx = idx.expect("a plan step is listed");
        let action = decode(buf[usize::from(idx)]);
        let after = answer(&mut g, &mut d, &mut x, fx.program(), &dec, idx);
        match action {
            Action::Mana { .. } => {
                assert_eq!(l, None, "a source step reported a pool");
                taps += 1;
                let Step::Decision(nd) = after else {
                    panic!("a mana ability ended the game");
                };
                dec = nd;
                n = roots::list_codes(&mut x, &mut g, &mut d, fx.program(), &dec, &mut buf);
            }
            Action::Cast { .. } => {
                live = l;
                cast = true;
                break;
            }
            other => panic!("a plan step is {other:?}"),
        }
    }
    assert!(cast, "the plan never cast: {plan:?}");
    assert_eq!(taps, usize::from(plan.n), "one answer per source");
    assert!(
        matches!(live, Some(Live::Exact | Live::Short | Live::Float)),
        "the cast step reported {live:?}"
    );
    assert!(!f.holds(), "the plan is held after the cast");
    let now: Vec<u16> = tapped(&mut g)
        .into_iter()
        .filter(|s| !before.contains(s))
        .collect();
    assert_eq!(
        now,
        source_set(&plan),
        "the slots tapped are the plan's sources"
    );
    let r_ = g.regions();
    assert!(
        !zone::segment(r_.order, r_.zones, r_.index, zone::stack(lay::N)).is_empty(),
        "the spell is not on the stack"
    );
}

/// (t) A decision that is not the plan's point drops it.
#[test]
fn another_decision_drops_the_plan() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let Some(r) = played_on(&fx) else {
        panic!("no played-on root with two plans");
    };
    let cfg = Config {
        sims: 8,
        payment_plans: 3,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program()).with_eval(super::no_base_prior());
    let base = outcome(&mut s, &r, fx.program(), SEED, &cfg).base;
    let plan = *plans_at(&r, &fx, base, 3)
        .as_slice()
        .first()
        .expect("a plan");
    let o = Outcome {
        plan: Some(plan),
        variant: Some(Variant::Plan),
        ..Outcome::default()
    };
    let mut g = Box::new(*r.g);
    let other_seat = Decision {
        answerer: (r.dec.answerer + 1) % 4,
        ..r.dec
    };
    let other_kind = Decision {
        kind: DecisionKind::Choose,
        ..r.dec
    };
    let other_frame = Decision {
        frame: r.dec.frame.wrapping_add(1),
        ..r.dec
    };
    for (what, dec) in [
        ("seat", other_seat),
        ("kind", other_kind),
        ("frame", other_frame),
    ] {
        let mut f = Follow::start(&o, &r.dec);
        assert!(f.holds());
        let got = f.next(&mut g, &dec, &r.codes);
        assert_eq!(got, (None, Some(Live::Dropped)), "another {what}");
        assert!(!f.holds(), "the plan is held after another {what}");
        assert_eq!(
            f.next(&mut g, &r.dec, &r.codes),
            (None, None),
            "nothing held"
        );
    }
    // A plan is only held at a priority decision.
    let choose = Follow::start(&o, &other_kind);
    assert!(!choose.holds(), "a plan held at a non-priority decision");
    assert!(!Follow::NONE.holds());
}

/// (t) Without the knob no outcome carries a plan.
#[test]
fn no_plan_without_the_knob() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: SIMS,
        payment_plans: 1,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program()).with_eval(super::no_base_prior());
    let built = played_on(&fx);
    for (i, r) in fx.all().chain(built.iter()).enumerate() {
        for seed in SEED..SEED + 4 {
            let o = outcome(&mut s, r, fx.program(), seed, &cfg);
            assert_eq!(
                (o.plan, o.root_plans),
                (None, 0),
                "root {i} ({}), seed {seed}",
                r.label
            );
        }
    }
}
