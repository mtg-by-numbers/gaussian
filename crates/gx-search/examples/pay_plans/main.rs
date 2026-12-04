//! `pay_plans`: how often a cast's payment has more than one plan that
//! matters (report only, SRCH-P0).
//!
//! Owner decision 12-04: mana payment becomes a search option (a cast with a
//! chosen payment plan is one tree edge, lane SRCH-P1). This example measures
//! how much that could matter before the search exists. It plays the fixed
//! four-seat Commander game the tree tests use (`gx-bench`'s
//! `real_cmdr::load_fixed`, seed 3, turns 40), every seat answering with
//! [`Heuristic`] under automatic payment (05 "Automatic payment"), and at every
//! priority decision whose answer is a `Cast` it asks [`plan::each_minimal`]
//! for the minimal paying subsets of the seat's ready mechanical sources.
//!
//! A plan's **signature** is an order-free wrapping sum over every candidate
//! source of the seat: the card and face, whether it is a creature, its mana
//! yield, counters, damage, public status bits, and whether the plan taps it.
//! No slot, so two identical basic lands swap to one signature. Two plans with
//! the same signature leave the same board behind. Each plan is also ranked by
//! what it leaves, lexicographic and larger better: (a) instant or flash cards
//! in hand the untapped sources still pay, (b) other hand cards they pay, (c)
//! creature sources left untapped, (d) units of mana left (no tie-break: the
//! signature is a hash, so it orders nothing). The report says how often
//! [`plan::best`] has a strictly lower rank than another plan.
//!
//! Fidelity: the total a cast locks (601.2f) has no public reader before the
//! `Cast` frame exists, so it is [`locked_total`] (printed cost plus mandatory
//! additional cost) and every such decision is counted as `approx_total`; it
//! misses cost modifications, the commander tax, X and a modal surcharge. A
//! face-down cast is its rule's {3} (708.4). Restricted mana (106.6) is 0 and
//! hand costs are read on face 0. The numbers carry `GX_COMMIT` when set.

gx_alloc::install!();

use std::process::ExitCode;

use gx_bench::real::Missing;
use gx_bench::real_cmdr;
use gx_core::control::cast::autopay::plan::{self, Cand, MAX_CANDS, MAX_PLANS};
use gx_core::control::cast::locked_total;
use gx_core::control::game::{Options, Setup};
use gx_core::control::step::id as stepid;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, commander, step,
};
use gx_core::legal::operand::{self, Action};
use gx_core::legal::{self};
use gx_core::mana;
use gx_policy::{Ctx as PolCtx, Heuristic, answer_with_names};
use gx_prog::format::FormatId;
use gx_prog::spell::Pips;
use gx_search::tree::pay::{self, Facts};
use gx_state::event::EmitStore;
use gx_state::event::emit::cast_as;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4 as lay;
use gx_state::zone;
use gx_view::ce::part::Program;

type St = lay::Store;
type Dv = lay::Derived;
/// Seats of the four-seat layout.
const N: usize = lay::N;
/// The seed the tree tests and `policy_random@4` play.
const SEED: u64 = 3;
/// The turn cap they play to.
const TURN_CAP: u32 = 40;
/// A hard cap so an unexpected loop cannot hang the example.
const MAX_DECISIONS: u64 = 200_000;
/// The cost of a face-down cast (CR 708.4).
const FACE_DOWN_COST: Pips = [0, 0, 0, 0, 0, 0, 0, 3];
/// The buckets the report splits by, in the order `Report::bucket` fills them.
const BUCKETS: [&str; 4] = [
    "all cast decisions",
    "holds an instant or flash card at sorcery speed",
    "a creature among the sources",
    "second or later cast of the turn",
];

/// The decisions, those with two or more signatures, those whose base plan
/// ranks below an alternative, and the signatures summed.
#[derive(Clone, Copy, Default)]
struct Bucket([u64; 4]);

/// Everything one run counts.
#[derive(Default)]
struct Report {
    buckets: [Bucket; 4],
    /// 1, 2, 3 and 4-or-more distinct signatures.
    hist: [u64; 4],
    /// Decisions whose total came from `locked_total`.
    approx: u64,
    nodes: u64,
    nodes_max: u32,
    budget: u64,
    full: u64,
    /// No spell for the face, unpayable, nothing enumerated, base not found.
    skips: [u64; 4],
}

/// `a` as a percentage of `b`, 0 when `b` is 0.
fn pct(a: u64, b: u64) -> f64 {
    if b == 0 {
        0.0
    } else {
        100.0 * a as f64 / b as f64
    }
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

/// The live game, and a fork with its own `Scratch` so measuring never
/// disturbs the posed list.
struct Play {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    fx: Box<Scratch>,
    fg: Box<St>,
    fd: Box<Dv>,
}

/// Plays the game and measures every cast decision it offers. `None` when the
/// card release is absent.
fn run() -> Option<Report> {
    let cmdr = match real_cmdr::load_fixed() {
        Ok(c) => c,
        Err(Missing::Absent) => {
            eprintln!("pay_plans: SKIP: {}", gx_front::ogram::ABSENT);
            return None;
        }
        Err(Missing::Broken(why)) => panic!("pay_plans: card release: {why}"),
    };
    let book = &cmdr.book;
    let decks: [&[u16]; N] = core::array::from_fn(|i| cmdr.decks[i].as_slice());
    let cmds: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&cmdr.commanders[i]));
    let mut w = Play {
        g: Box::new(St::EMPTY),
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        fx: Box::new(Scratch::ZERO),
        fg: Box::new(St::EMPTY),
        fd: Box::new(Dv::ZERO),
    };
    w.g.set_rng(&Xoshiro256::from_seed(SEED));
    let first = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *w.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: FormatId::Commander as u8,
        };
        commander::start_with(&mut cx, &setup, &cmds, Options { autopay: true })
            .expect("pay_plans: start");
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *w.x);
        match step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env) {
            Ok(Outcome::Decision(o)) => o,
            other => panic!("pay_plans: first step: {other:?}"),
        }
    };
    let mut pols = [Heuristic::new(); N];
    let mut ords = [0u32; N];
    let mut code_buf = [0u32; 1024];
    let mut report = Report::default();
    let mut o = Outcome::Decision(first);
    let (mut decisions, mut turn_now, mut casts) = (0u64, u32::MAX, [0u16; N]);
    while let Outcome::Decision(dec) = o {
        let turn = EmitStore::regions(&mut *w.g).turn_plan.turn_no;
        if turn > TURN_CAP || decisions >= MAX_DECISIONS {
            break;
        }
        if turn != turn_now {
            (turn_now, casts) = (turn, [0; N]);
        }
        let n = list_codes(&mut w.x, &mut w.g, &mut w.d, book, &dec, &mut code_buf);
        let s = usize::from(dec.answerer);
        let pcx = PolCtx {
            seed: SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] = ords[s].saturating_add(1);
        let chars = gx_view::chars::pull(&*w.g, &mut *w.d, book, &mut *w.x)
            .ok()
            .map(|_| gx_view::derive::Buffer::view(&*w.d));
        let names = book.choosable_names();
        let ans = answer_with_names(
            &mut pols[s],
            &mut *w.g,
            chars,
            &dec,
            &code_buf[..n],
            &pcx,
            names,
        );
        if dec.kind == DecisionKind::Priority
            && let Some(&code) = code_buf.get(usize::from(ans))
            && let Action::Cast { slot, face, mode } = operand::decode(code)
        {
            let later = casts[s] > 0;
            casts[s] = casts[s].saturating_add(1);
            let sorcery = sorcery_speed(&mut w.g, dec.answerer);
            measure(
                &mut w,
                book,
                dec.answerer,
                (slot, face, mode),
                (later, sorcery),
                &mut report,
            );
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *w.x);
        o = match apply::<NoJournal, (), St, StoreRng>(
            &mut w.g,
            &mut w.d,
            &mut (),
            &mut env,
            dec.tag,
            ans,
        ) {
            Ok(o) => o,
            Err(e) => panic!("pay_plans: apply: {e:?}"),
        };
        decisions += 1;
    }
    Some(report)
}

/// Whether `seat` acts at sorcery speed: its own main phase with an empty
/// stack (CR 307.5, 117.1a).
fn sorcery_speed(g: &mut St, seat: u8) -> bool {
    let r = g.regions();
    let main = r.turn_plan.cursor == stepid::MAIN1 || r.turn_plan.cursor == stepid::MAIN2;
    main && r.turn_plan.active == seat
        && zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty()
}

/// Measures one cast decision: its plans, their signatures and their ranks.
fn measure(
    w: &mut Play,
    program: &dyn Program,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
    (later, sorcery): (bool, bool),
    report: &mut Report,
) {
    let Some(cell) = w.g.regions().slots.get(usize::from(slot)).copied() else {
        return;
    };
    let total = if mode == cast_as::FACE_DOWN {
        FACE_DOWN_COST
    } else {
        let Some(spell) = program.spell(cell.card, face) else {
            report.skips[0] += 1;
            return;
        };
        report.approx += 1;
        locked_total(&spell, &[0; 8])
    };
    gx_state::fork::n4::fork(&w.g, &w.d, &mut w.fg, &mut w.fd);
    let mut cands = [Cand::EMPTY; MAX_CANDS];
    let mut sigs = [[0u64; 2]; MAX_CANDS];
    let mut held = [(FACE_DOWN_COST, false); pay::MAX_HELD];
    let (pool, n, held_n) = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, program, &mut *w.fx);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut *w.fg, &mut *w.fd, &mut log, &mut env);
        let pool = mana::pool(cx.g, seat);
        let Some(n) = plan::collect(&mut cx, seat, None, &mut cands) else {
            return;
        };
        for i in 0..n {
            let Ok(slot) = u16::try_from(cands[i].key) else {
                continue;
            };
            let Some(facts): Option<Facts> = pay::facts(&mut *cx.g, slot) else {
                continue;
            };
            sigs[i] = pay::source_sigs(&cands[i], facts);
        }
        let hn = pay::held(cx.g, program, seat, &mut held);
        (pool, n, hn)
    };
    let (cands, sigs) = (&cands[..n], &sigs[..n]);
    let mut masks = [0u32; MAX_PLANS];
    let Some(found) = plan::each_minimal_tally(&pool, &total, cands, 0, &mut masks) else {
        report.skips[1] += 1;
        return;
    };
    if found.plans == 0 {
        report.skips[2] += 1;
        return;
    }
    let masks = &masks[..found.plans];
    let mut seen: Vec<u64> = Vec::new();
    for &m in masks {
        let sig = pay::rank_of(cands, sigs, &[], m).1;
        if !seen.contains(&sig) {
            seen.push(sig);
        }
    }
    let mut out = [false; MAX_CANDS];
    let mut below = false;
    if plan::best(&pool, &total, cands, &mut out[..n]).is_some() {
        let base = out
            .iter()
            .take(n)
            .enumerate()
            .fold(0u32, |a, (i, &b)| a | u32::from(b) << i);
        let base = pay::rank_of(cands, sigs, &held[..held_n], base);
        for &m in masks {
            let rank = pay::rank_of(cands, sigs, &held[..held_n], m);
            below |= rank.0 > base.0;
        }
    } else {
        report.skips[3] += 1;
    }
    let member = [
        true,
        sorcery && held.iter().any(|h| h.1),
        cands.iter().any(|c| c.creature),
        later,
    ];
    for (b, _) in report.buckets.iter_mut().zip(member).filter(|(_, m)| *m) {
        let [d, multi, bel, plans] = &mut b.0;
        *d += 1;
        *multi += u64::from(seen.len() >= 2);
        *bel += u64::from(below);
        *plans += seen.len() as u64;
    }
    report.hist[seen.len().clamp(1, 4) - 1] += 1;
    report.nodes += u64::from(found.nodes);
    report.nodes_max = report.nodes_max.max(found.nodes);
    report.budget += u64::from(found.budget);
    report.full += u64::from(found.full);
}

fn main() -> ExitCode {
    let Some(report) = run() else {
        return ExitCode::FAILURE;
    };
    let commit = std::env::var("GX_COMMIT").unwrap_or_else(|_| "unknown".to_string());
    let [all, multi, below, plans] = report.buckets[0].0;
    println!("pay_plans @ commit={commit}");
    println!(
        "cast decisions: {all} (approx_total {}, face-down {})",
        report.approx,
        all - report.approx
    );
    let h = report.hist.map(|n| format!("{n} ({:.1}%)", pct(n, all)));
    println!(
        "distinct signatures: 1 = {}, 2 = {}, 3 = {}, 4+ = {}",
        h[0], h[1], h[2], h[3]
    );
    println!("2 or more signatures: {multi} ({:.1}%)", pct(multi, all));
    println!(
        "base plan ranks below an alternative: {below} ({:.1}%)",
        pct(below, all)
    );
    println!(
        "plans per decision: mean {:.2}; enumerator nodes mean {:.1}, max {}; \
         stopped at the node budget {}, at {MAX_PLANS} plans {}",
        pct(plans, all) / 100.0,
        pct(report.nodes, all) / 100.0,
        report.nodes_max,
        report.budget,
        report.full
    );
    let k = report.skips;
    println!(
        "skipped: no spell for the face {}, unpayable from the sources {}, \
         nothing enumerated {}, base plan not found {}\n",
        k[0], k[1], k[2], k[3]
    );
    for (label, b) in BUCKETS.iter().zip(report.buckets) {
        let [d, multi, below, plans] = b.0;
        println!(
            "{label}: decisions = {d}, 2+ signatures = {multi} ({:.1}%), \
             base plan below an alternative = {below} ({:.1}%), plans mean {:.2}",
            pct(multi, d),
            pct(below, d),
            pct(plans, d) / 100.0
        );
    }
    ExitCode::SUCCESS
}
