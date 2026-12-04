//! `playout_poc SIMS HORIZON fork|mark [heuristic]`: plans every root of one
//! real four-seat Commander game and prints, per root, its options, the
//! simulations run, the decisions rolled out and the choice; then the totals.
//!
//! This is the workload the cost of a plan is measured on (Callgrind between
//! two `SIMS` counts): the roots do not depend on `SIMS`, so the difference is
//! the simulations alone. `heuristic` makes `gx_policy::Heuristic` the rollout
//! policy (report only: it pulls `chars` before every decision).
//!
//! A root is taken at a decision outside the mulligan round: the undo buffer
//! a `Mark` child writes cannot hold a mulligan round's rollouts (each
//! re-shuffled library stages its order, CR 103.5), so a mark child stalls
//! there and the two children would not be the same game.
//!
//! The game is the one `policy_random@4` plays: `gx_policy::Random` at seed 3
//! over `gx_bench::real_cmdr::load_fixed`'s four Commander decks, roots taken
//! every fifty decisions that pose at least two options, at most eight.

gx_alloc::install!();

use std::process::ExitCode;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, commander, step,
};
use gx_core::legal;
use gx_policy::{Ctx as PolCtx, Policy, Random, answer_with_names};
use gx_prog::format::FormatId;
use gx_search::playout::{Cfg, Child, Plan, Planner, Root};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4 as lay;
use gx_view::ce::part::Program;

type St = lay::Store;
type Dv = lay::Derived;
/// Seats of the four-seat layout.
const N: usize = lay::N;
/// The seed `policy_random@4` plays.
const SEED: u64 = 3;
/// The turn cap `policy_random@4` plays to.
const TURN_CAP: u32 = 40;
/// A hard cap so an unexpected loop cannot hang the example.
const MAX_DECISIONS: u64 = 200_000;
/// Every this many decisions, a decision with two or more options is a root.
const EVERY: u64 = 50;
/// At most this many roots.
const ROOTS: usize = 8;
/// The planner's own seed (the test's).
const PLAN_SEED: u64 = 0x5eed_0000_0001;

/// One root: the position, its posed decision and its legal list.
struct RootData {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    dec: Decision,
    codes: Vec<u32>,
}

fn usage() -> ExitCode {
    eprintln!("usage: playout_poc SIMS HORIZON fork|mark [heuristic]");
    ExitCode::from(2)
}

/// The decision's legal list into `out`, returning its length.
fn list_codes(
    x: &mut Scratch,
    g: &mut St,
    d: &mut Dv,
    program: &dyn Program,
    dec: &Decision,
    out: &mut [u32; 1024],
) -> usize {
    if let Some(codes) = legal::posed(&*x, &*g, dec)
        && let Some(dst) = out.get_mut(..codes.len())
    {
        dst.copy_from_slice(codes);
        return codes.len();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return 0;
    };
    let n = usize::from(dec.count).min(out.len());
    let mut sink = legal::Sink::all(&mut out[..n]);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    n
}

/// The game the roots come from, or `None` when the card release is absent.
fn roots() -> Option<(RealCmdr, Vec<RootData>)> {
    let cmdr = match real_cmdr::load_fixed() {
        Ok(c) => c,
        Err(Missing::Absent) => {
            eprintln!("playout_poc: SKIP: {}", gx_front::ogram::ABSENT);
            return None;
        }
        Err(Missing::Broken(why)) => {
            eprintln!("playout_poc: card release: {why}");
            return None;
        }
    };
    let mut roots = Vec::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(SEED));
    let book = &cmdr.book;
    let decks: [&[u16]; N] = core::array::from_fn(|i| cmdr.decks[i].as_slice());
    let cmds: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&cmdr.commanders[i]));
    let first = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: FormatId::Commander as u8,
        };
        commander::start_with(&mut cx, &setup, &cmds, Options { autopay: true })
            .expect("playout_poc: start");
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        match step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env) {
            Ok(Outcome::Decision(o)) => o,
            other => panic!("playout_poc: first step: {other:?}"),
        }
    };
    let mut pols = [Random; N];
    let mut ords = [0u32; N];
    let mut code_buf = [0u32; 1024];
    let mut o = Outcome::Decision(first);
    let mut decisions = 0u64;
    let mut next = 0u64;
    while let Outcome::Decision(dec) = o {
        let turn = EmitStore::regions(&mut *g).turn_plan.turn_no;
        if turn > TURN_CAP || decisions >= MAX_DECISIONS || roots.len() >= ROOTS {
            break;
        }
        let n = list_codes(&mut x, &mut g, &mut d, book, &dec, &mut code_buf);
        // No root in the mulligan round: see this file's header.
        if decisions >= next && dec.count >= 2 && dec.kind != DecisionKind::Mulligan {
            roots.push(RootData {
                g: Box::new(*g),
                d: Box::new(*d),
                x: Box::new(*x),
                dec,
                codes: code_buf[..n].to_vec(),
            });
            next = decisions + EVERY;
        }
        let s = usize::from(dec.answerer);
        let cx = PolCtx {
            seed: SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] = ords[s].saturating_add(1);
        let ans = answer_with_names(
            &mut pols[s],
            &mut *g,
            None,
            &dec,
            &code_buf[..n],
            &cx,
            book.choosable_names(),
        );
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        o = match apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut env,
            dec.tag,
            ans,
        ) {
            Ok(o) => o,
            Err(e) => panic!("playout_poc: apply: {e:?}"),
        };
        decisions += 1;
    }
    Some((cmdr, roots))
}

/// Plans every root with `pol`, printing one line per root and the totals.
fn run<P: Policy + Clone>(cmdr: &RealCmdr, roots: &mut [RootData], cfg: &Cfg, pol: &P) {
    let program: &dyn Program = &cmdr.book;
    let mut planner = Planner::new();
    let mut sims = 0u32;
    let mut decisions = 0u64;
    let mut stalled = 0u32;
    for (i, r) in roots.iter_mut().enumerate() {
        let options = usize::from(r.dec.count).min(usize::from(cfg.max_options));
        let mut root = Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
        let plan: Plan = planner
            .plan(&mut root, cfg, pol)
            .unwrap_or_else(|e| panic!("playout_poc: root {i}: {e:?}"));
        r.dec = root.dec();
        stalled += plan.stalled;
        sims += plan.sims;
        decisions += plan.decisions;
        println!(
            "root {i} options={options} sims={} stalled={} decisions={} choice={}",
            plan.sims, plan.stalled, plan.decisions, plan.choice
        );
    }
    println!("work sims={sims} decisions={decisions} stalled={stalled}");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(sims), Some(horizon), Some(child)) = (args.first(), args.get(1), args.get(2)) else {
        return usage();
    };
    let (Ok(sims), Ok(horizon)) = (sims.parse::<u16>(), horizon.parse::<u32>()) else {
        return usage();
    };
    let child = match child.as_str() {
        "fork" => Child::Fork,
        "mark" => Child::Mark,
        _ => return usage(),
    };
    let Some((cmdr, mut roots)) = roots() else {
        return ExitCode::FAILURE;
    };
    let cfg = Cfg {
        sims_per_option: sims,
        horizon,
        max_options: 8,
        seed: PLAN_SEED,
        child,
    };
    match args.get(3).map(String::as_str) {
        None => run(&cmdr, &mut roots, &cfg, &Random),
        Some("heuristic") => run(&cmdr, &mut roots, &cfg, &gx_policy::Heuristic::new()),
        Some(_) => return usage(),
    }
    ExitCode::SUCCESS
}
