//! (s) A cast's payment plan is a search option behind `Config::payment_plans`
//! (owner 12-04): at a searched priority point whose lead candidate is a
//! `Cast`, up to two more plans are offered as macro edges after it, keyed by
//! the 16-bit signature of what they leave (bits 8-23 of the cast's key).
//!
//! - At `payment_plans: 3` a plan edge is the lead cast's key with an odd,
//!   non-zero signature: the same class, object and cast mode, and the node
//!   holds no two plans of one signature.
//! - Playing a plan edge pre-taps its sources at priority (CR 605.3a, which
//!   keeps the same point) and then casts the spell (CR 601.2g-h), leaving the
//!   spell on the stack and exactly the plan's sources tapped.
//! - Two identical sources have one signature, so one plan edge, and tapping a
//!   source is part of the sum.
//! - At `payment_plans: 1` (the default) nothing changes: no plan edge and an
//!   `Outcome` equal to `Config::DEFAULT`'s at 64 simulations.
//!
//! The fixture's own roots hold one cast lead, payable from one source, so the
//! plan tests also play on from the first fixture root until a real position
//! whose lead cast has two distinct-signature plans.

use gx_core::control::cast::autopay::plan::Cand;
use gx_core::control::{Decision, DecisionKind, Env, Outcome as Step, StoreRng, apply};
use gx_core::legal::class;
use gx_core::legal::operand::{Action, decode};
use gx_policy::{Ctx as PolCtx, Heuristic, answer_with_names};
use gx_search::determinise::{Dv, Redeal, St, world_seed};
use gx_search::sim::Config;
use gx_search::tree::Searcher;
use gx_search::tree::pay::{self, Buf, Plan};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::play::scratch::Scratch;
use gx_state::play::store as lay;
use gx_state::zone;
use gx_view::ce::part::Program;

use super::{GATE, outcome, roots};

/// The simulations the "off is main" comparison runs.
const SIMS: u32 = 64;
/// The seed every test here searches at (`super::SEED`).
const SEED: u64 = super::SEED;
/// The decisions the plan fixture plays on for (a turn cap ends it anyway).
const MAX_DECISIONS: u64 = 4000;

/// `r`'s world 0 (the world `Searcher::run` reads its root candidates in), or
/// a plain copy of the root when the redeal refuses it.
pub(super) fn world0(r: &roots::Root) -> (Box<St>, Box<Dv>) {
    // Boxed: a world is too big for a debug-build test thread's stack.
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut redeal = Redeal::new();
    match redeal.world(
        &r.g,
        &r.d,
        &mut g,
        &mut d,
        r.dec.answerer,
        world_seed(SEED, 0),
    ) {
        Ok(_) => (g, d),
        Err(_) => (Box::new(*r.g), Box::new(*r.d)),
    }
}

/// The plans at `r`'s lead cast in world 0, for the base answer `base`.
pub(super) fn plans_at(r: &roots::Root, fx: &roots::Fixture, base: u16, max: u8) -> pay::Plans {
    let (mut g, mut d) = world0(r);
    let mut x = Box::new(Scratch::ZERO);
    let mut buf = Buf {
        g: &mut g,
        d: &mut d,
        x: &mut x,
    };
    pay::plans(
        &mut buf,
        fx.program(),
        r.dec.answerer,
        r.codes[usize::from(base)],
        &r.codes,
        max,
    )
}

/// Applies code index `idx` of `dec` in the world.
pub(super) fn answer(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    program: &dyn Program,
    dec: &Decision,
    idx: u16,
) -> Step {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    apply::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env, dec.tag, idx).expect("pay: apply")
}

/// The plan edges among a root's candidates: `(index, key state)`. A plan
/// edge is the lead cast's key with its signature in bits 8-23, so it has the
/// lead's class, object and aux byte and a non-zero state (another candidate's
/// state is a public-state digest, and its class is not `CAST`).
pub(super) fn plan_edges(o: &gx_search::tree::Outcome) -> Vec<(usize, u16)> {
    let lead = o.root_keys[0];
    (1..usize::from(o.root_n))
        .filter_map(|k| {
            let key = o.root_keys[k];
            (key.state() != 0
                && key.class() == lead.class()
                && key.0 >> 24 == lead.0 >> 24
                && key.aux() == lead.aux())
            .then_some((k, key.state()))
        })
        .collect()
}

/// The slots `p` taps, ascending.
pub(super) fn source_set(p: &Plan) -> Vec<u16> {
    let mut v: Vec<u16> = p.src[..usize::from(p.n)].iter().map(|s| s.slot).collect();
    v.sort_unstable();
    v
}

/// Plays on from the first fixture root with the base policy until a priority
/// decision whose answer is a cast with two distinct-signature plans.
pub(super) fn played_on(fx: &roots::Fixture) -> Option<roots::Root> {
    let start = fx.roots.first()?;
    // Boxed: these are too big for a debug-build test thread's stack.
    let (mut g, mut d) = (Box::new(*start.g), Box::new(*start.d));
    let mut x = Box::new(Scratch::ZERO);
    let mut buf = [0u32; 1024];
    let mut pols = [Heuristic::new(); roots::N];
    let mut ords = [0u32; roots::N];
    let mut dec = start.dec;
    for decisions in 0..MAX_DECISIONS {
        let turn = EmitStore::regions(&mut *g).turn_plan.turn_no;
        if turn > 40 {
            break;
        }
        let n = roots::list_codes(&mut x, &mut g, &mut d, &fx.cmdr.book, &dec, &mut buf);
        let s = usize::from(dec.answerer);
        let pcx = PolCtx {
            seed: SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] = ords[s].saturating_add(1);
        let chars = gx_view::chars::pull(&*g, &mut *d, &fx.cmdr.book, &mut *x)
            .ok()
            .map(|_| gx_view::derive::Buffer::view(&*d));
        let ans = answer_with_names(
            &mut pols[s],
            &mut *g,
            chars,
            &dec,
            &buf[..n],
            &pcx,
            fx.cmdr.book.choosable_names(),
        );
        if dec.kind == DecisionKind::Priority
            && let Some(&code) = buf.get(usize::from(ans))
            && matches!(decode(code), Action::Cast { .. })
        {
            let (mut g2, mut d2) = (g.clone(), d.clone());
            let mut x2 = Box::new(Scratch::ZERO);
            let mut pb = Buf {
                g: &mut g2,
                d: &mut d2,
                x: &mut x2,
            };
            let plans = pay::plans(&mut pb, fx.program(), dec.answerer, code, &buf[..n], 3);
            if plans.n >= 2 {
                return Some(roots::Root {
                    label: format!("played@{decisions}"),
                    g,
                    d,
                    dec,
                    codes: buf[..n].to_vec(),
                });
            }
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, fx.program(), &mut *x);
        match apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, ans)
        {
            Ok(Step::Decision(nd)) => dec = nd,
            _ => return None,
        }
    }
    None
}

/// (s) At three plans the lead cast gets plan edges beside it.
#[test]
fn a_plan_is_an_edge_of_the_lead_cast() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 8,
        payment_plans: 3,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    let built = played_on(&fx);
    let all: Vec<&roots::Root> = fx.all().chain(built.iter()).collect();
    let mut with_plans = 0;
    for (i, r) in all.iter().enumerate() {
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg);
        if !matches!(decode(r.codes[usize::from(o.base)]), Action::Cast { .. }) {
            continue;
        }
        let edges = plan_edges(&o);
        if edges.is_empty() {
            continue;
        }
        with_plans += 1;
        assert_eq!(
            o.root_keys[0].class(),
            class::CAST,
            "root {i} ({}): a plan edge without a cast lead",
            r.label
        );
        // The plans the edges stand for, read in the same world.
        let plans = plans_at(r, &fx, o.base, 3);
        assert_eq!(
            plans.n as usize,
            edges.len(),
            "root {i} ({}): the edges and the plan set disagree: {plans:?}",
            r.label
        );
        for &(_, state) in &edges {
            assert_eq!(
                state & 1,
                1,
                "root {i} ({}): a plan edge state {state:#06x} is even",
                r.label
            );
            assert!(
                plans.get(state).is_some(),
                "root {i} ({}): edge state {state:#06x} has no plan: {plans:?}",
                r.label
            );
        }
        // No two plan edges share a signature: the node holds one plan per
        // signature, which is what makes two identical sources one plan.
        let mut states: Vec<u16> = edges.iter().map(|&(_, s)| s).collect();
        states.sort_unstable();
        states.dedup();
        assert_eq!(
            states.len(),
            edges.len(),
            "root {i} ({}): a merged plan",
            r.label
        );
    }
    assert!(
        with_plans > 0,
        "no fixture root listed a plan edge at payment_plans = 3"
    );
}

/// (s) Two identical sources have one signature; tapping a source is part of
/// the sum, so two plans that differ only by which of the two they tap cannot
/// get two edges.
#[test]
fn two_identical_sources_have_one_signature() {
    let facts = [0x5eed_1234, 0, 0, 0, 0, 0];
    let one = Cand::one(7, false, 1);
    let s = pay::source_sigs(&one, facts);
    assert_ne!(s[0], s[1], "tapping a source is not part of the signature");
    let other = pay::source_sigs(&Cand::one(9, true, 2), facts);
    let sigs = [s, s, other];
    assert_eq!(
        pay::signature(&sigs, 1 << 0),
        pay::signature(&sigs, 1 << 1),
        "two identical sources gave two signatures"
    );
    assert_ne!(
        pay::signature(&sigs, 1 << 0) as u16,
        pay::signature(&sigs, 1 << 2) as u16,
        "two distinct sources gave one signature"
    );
    assert_ne!(
        pay::signature(&sigs, 0) as u16,
        pay::signature(&sigs, 1 << 0) as u16,
        "tapping a source is not part of the signature"
    );
}

/// (s) Playing a plan edge: pre-tap its sources at priority, then cast.
#[test]
fn playing_a_plan_taps_exactly_its_sources_and_casts() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 8,
        payment_plans: 3,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    let built = played_on(&fx);
    let all: Vec<&roots::Root> = fx.all().chain(built.iter()).collect();
    let mut played = 0;
    for (i, r) in all.iter().enumerate() {
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg);
        let edges = plan_edges(&o);
        let Some(&(_, state)) = edges.first() else {
            continue;
        };
        let plans = plans_at(r, &fx, o.base, 3);
        let Some(plan) = plans.get(state) else {
            continue;
        };
        let (mut g, mut d) = world0(r);
        let mut x = Box::new(Scratch::ZERO);
        let mut buf = [0u32; 1024];
        let mut dec = r.dec;
        assert_eq!(dec.kind, DecisionKind::Priority, "root {i}: not priority");
        let mut n = roots::list_codes(&mut x, &mut g, &mut d, fx.program(), &dec, &mut buf);
        // What is untapped before the plan runs, so "exactly" can be read.
        let untapped = |g: &mut St| -> Vec<u16> {
            g.regions()
                .slots
                .iter()
                .enumerate()
                .filter(|(_, s)| {
                    s.status & zone::status::TAPPED == 0 && zone::kind(s.zone, lay::N).is_public()
                })
                .filter_map(|(i, _)| u16::try_from(i).ok())
                .collect()
        };
        let before = untapped(&mut g);
        let mut cast = false;
        for _step in 0..32 {
            let Some(idx) = pay::plan_step(&mut g, &buf[..n], plan) else {
                panic!(
                    "root {i} ({}): a plan step is not listed: {plan:?}",
                    r.label
                );
            };
            let action = decode(buf[usize::from(idx)]);
            let after = answer(&mut g, &mut d, &mut x, fx.program(), &dec, idx);
            match action {
                Action::Mana { slot, .. } => {
                    assert!(
                        g.regions().slots[usize::from(slot)].status & zone::status::TAPPED != 0,
                        "root {i} ({}): {slot} did not tap",
                        r.label
                    );
                    let Step::Decision(nd) = after else {
                        panic!("root {i}: a mana ability ended the game");
                    };
                    assert_eq!(
                        (nd.kind, nd.answerer, nd.frame),
                        (dec.kind, dec.answerer, dec.frame),
                        "root {i} ({}): activating a mana ability moved the point",
                        r.label
                    );
                    dec = nd;
                    n = roots::list_codes(&mut x, &mut g, &mut d, fx.program(), &dec, &mut buf);
                }
                Action::Cast { .. } => {
                    let plan_slots = source_set(plan);
                    for slot in &before {
                        let now = g.regions().slots[usize::from(*slot)].status
                            & zone::status::TAPPED
                            != 0;
                        assert_eq!(
                            now,
                            plan_slots.contains(slot),
                            "root {i} ({}): slot {slot} tapped = {now}, plan {plan_slots:?}",
                            r.label
                        );
                    }
                    let r_ = g.regions();
                    assert!(
                        !zone::segment(r_.order, r_.zones, r_.index, zone::stack(lay::N))
                            .is_empty(),
                        "root {i} ({}): the spell is not on the stack",
                        r.label
                    );
                    cast = true;
                    break;
                }
                _ => panic!("root {i}: a plan step is {action:?}"),
            }
        }
        assert!(cast, "root {i} ({}): the plan never cast", r.label);
        played += 1;
    }
    assert!(played > 0, "no fixture root played a plan edge");
}

/// (s) With the option off (the default), nothing changes.
#[test]
fn the_option_off_is_main() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    assert_eq!(Config::DEFAULT.payment_plans, 1);
    let off = Config {
        sims: SIMS,
        payment_plans: 1,
        ..Config::DEFAULT
    };
    let today = Config {
        sims: SIMS,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    let mut fresh = Searcher::new(fx.program());
    for (i, r) in fx.all().enumerate() {
        let one = outcome(&mut s, r, fx.program(), SEED, &off);
        let main = outcome(&mut fresh, r, fx.program(), SEED, &today);
        assert_eq!(one, main, "root {i} ({}): the knob off moved it", r.label);
        assert!(
            plan_edges(&one).is_empty(),
            "root {i} ({}): a plan edge with the knob off",
            r.label
        );
        assert_eq!(
            (one.plan_short, one.plan_float, one.plan_merged),
            (0, 0, 0),
            "root {i} ({}): plan counters with the knob off",
            r.label
        );
    }
}

/// (s) At `payment_plans: 2` (the pair example's `-pay2` arm) a position whose
/// lead cast has plans lists one plan edge, the tree visits it, and
/// `plan_merged` counts the repeats of the kept plan's signature (it read 0 at
/// two plans because the kept set was full before a repeat was looked at).
/// `plan_exact` counts the plans that pay exactly; `plan_short` and
/// `plan_float` count only a shortfall or a surplus.
#[test]
fn two_plans_expand_an_edge_and_feed_the_counters() {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let cfg = Config {
        sims: 24,
        payment_plans: 2,
        ..Config::DEFAULT
    };
    let mut s = Searcher::new(fx.program());
    let built = played_on(&fx);
    let (mut edges, mut visited, mut merged, mut played) = (0, 0, 0, 0);
    for r in fx.all().chain(built.iter()) {
        let o = outcome(&mut s, r, fx.program(), SEED, &cfg);
        let e = plan_edges(&o);
        assert!(
            e.len() <= 1,
            "{}: {} plan edges at two plans",
            r.label,
            e.len()
        );
        edges += e.len();
        visited += e.iter().filter(|&&(k, _)| o.root_visits[k] > 0).count();
        merged += o.plan_merged;
        played += o.plan_short + o.plan_float + o.plan_exact;
    }
    assert!(edges > 0, "no plan edge at payment_plans = 2");
    assert!(visited > 0, "plan edges were listed but never visited");
    assert!(merged > 0, "plan_merged read 0 at payment_plans = 2");
    assert!(
        played > 0,
        "no played plan edge reached plan_short/float/exact"
    );
}
