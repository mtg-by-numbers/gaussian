//! Activation listing (`gx-core::control::activate`): the four-seat Commander
//! game `policy_cost::verify` plays ends in the same state whether a policy
//! answers every decision live or the recorded answers are replayed, when the
//! activation affordability test rules an ability out on its cached full
//! potential before paying `costs::lost` and a second potential walk.
//!
//! The listing is what a decision answers over, so one legal option gained or
//! lost changes the answers the recorded game replays and the end-state blob
//! hash with them: equal hashes mean the same option list at every decision,
//! under an engine policy (`Heuristic`) and under a random one (`Random`),
//! whose games differ. Prints each hash so a run can be compared across
//! branches; never prints a card name.
//!
//! [`listing_reuse_census`] (`--ignored`: a report, never a gate) plays the
//! same two games and counts, at every `DecisionKind::Priority` decision, how
//! often the seat's posed list equals its previous one and how often nothing
//! the list is read from moved: the facet generations (`derived`, 64 bits)
//! except `CONTROL`, then except `CONTROL` and `TURN`, then except those and
//! `POOL`. That is the hit rate a cross-decision listing memo keyed on the
//! facet generations could have if timing were re-checked at each listing
//! (D-IL1); it measures, it recommends nothing.

gx_alloc::install!();

use gx_bench::policy_cost;
use gx_bench::real::RealBook;
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_bench::suite::Error;
use gx_bench::transition::n4::{Dv, N, St};
use gx_core::control::commander;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_policy::{Ctx as PolCtx, Heuristic, Policy, Random, answer_with_names};
use gx_prog::format::FormatId;
use gx_state::event::facet::{self, NAMES};
use gx_state::event::{EmitDerived, EmitStore};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

/// Plays the pair once, checks it, and returns `(policy, replay)` hashes.
fn play(name: &str, check: policy_cost::PairCheck) -> (u128, u128) {
    println!(
        "activation_listing ({name}): {} decisions, policy {:032x}, replay {:032x}",
        check.policy_decisions, check.policy_hash, check.replay_hash
    );
    assert!(check.policy_decisions > 0, "{name}: zero decisions");
    assert_eq!(
        check.policy_decisions, check.replay_decisions,
        "{name}: decision count mismatch"
    );
    assert_eq!(
        check.policy_hash, check.replay_hash,
        "{name}: end-state hash mismatch"
    );
    assert_eq!(check.policy_allocs, 0, "{name}: policy run allocated");
    assert_eq!(check.replay_allocs, 0, "{name}: replay run allocated");
    (check.policy_hash, check.replay_hash)
}

fn verify<P: gx_policy::Policy + Copy>(name: &str, pol: P) -> Option<(u128, u128)> {
    let Some(check) = policy_cost::verify(pol).unwrap_or_else(|e| panic!("verify {name}: {e:?}"))
    else {
        println!(
            "activation_listing ({name}): SKIP: {}",
            gx_front::ogram::ABSENT
        );
        return None;
    };
    Some(play(name, check))
}

#[test]
fn the_activation_listing_is_the_same_game_under_either_policy() {
    let heuristic = verify("heuristic", Heuristic::new());
    let random = verify("random", Random);
    let (Some(heuristic), Some(random)) = (heuristic, random) else {
        return;
    };
    // Two different games: one hash pair, not two runs of the same list.
    assert_ne!(
        heuristic.0, random.0,
        "the heuristic and random games must differ"
    );
}

// ------------------------------------------------------- the reuse census

/// Facet generations `derived` keeps: one per facet bit, 64 (D12).
const GEN_BITS: usize = 64;
/// The legal list's capacity, as `policy_cost` sizes it.
const CODES: usize = 1024;
/// Hard decision cap matching `policy_cost::MAX_DECISIONS`.
const MAX_DECISIONS: u64 = 200_000;
/// The facet bits a memo key must ignore, as bit indexes (`facet::bit`).
const B_CONTROL: usize = facet::bit::CONTROL as usize;
const B_TURN: usize = facet::bit::TURN as usize;
const B_POOL: usize = facet::bit::POOL as usize;

/// The engine buffers, kept across the whole game (as `policy_cost` does).
struct Buffers {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl Buffers {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }
}

/// One seat's previous priority snapshot: its posed list and the 64 facet
/// generations at that decision.
struct Snap {
    codes: [u32; CODES],
    len: usize,
    gens: [u32; GEN_BITS],
    seen: bool,
}

impl Snap {
    fn zero() -> Self {
        Self {
            codes: [0; CODES],
            len: 0,
            gens: [0; GEN_BITS],
            seen: false,
        }
    }
}

/// What the census counts, per game.
struct Counts {
    decisions: u64,
    priority: u64,
    pass_only: u64,
    same_list: u64,
    quiet_all: u64,
    quiet_all_same: u64,
    quiet_no_turn: u64,
    quiet_no_turn_same: u64,
    quiet_no_turn_pool: u64,
    quiet_no_turn_pool_same: u64,
    moved: [u64; GEN_BITS],
    moved_n: u64,
}

impl Counts {
    fn zero() -> Self {
        Self {
            decisions: 0,
            priority: 0,
            pass_only: 0,
            same_list: 0,
            quiet_all: 0,
            quiet_all_same: 0,
            quiet_no_turn: 0,
            quiet_no_turn_same: 0,
            quiet_no_turn_pool: 0,
            quiet_no_turn_pool_same: 0,
            moved: [0; GEN_BITS],
            moved_n: 0,
        }
    }
}

/// The posed list, copying into `out` (as `policy_cost::list_codes` does).
fn list_codes(
    bufs: &mut Buffers,
    book: &RealBook,
    dec: &Decision,
    out: &mut [u32; CODES],
) -> usize {
    if let Some(codes) = legal::posed(&*bufs.x, &*bufs.g, dec)
        && let Some(dst) = out.get_mut(..codes.len())
    {
        dst.copy_from_slice(codes);
        return codes.len();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, &mut *bufs.x);
    let mut log = ();
    let mut cx =
        Ctx::<NoJournal, (), St, StoreRng>::new(&mut bufs.g, &mut bufs.d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return 0;
    };
    let n = usize::from(dec.count).min(out.len());
    let mut sink = legal::Sink::all(&mut out[..n]);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    n
}

/// The game `policy_cost` plays: `SEED`, 40 life, Commander, automatic payment.
fn start_commander(bufs: &mut Buffers, cmdr: &RealCmdr) -> Result<Decision, Error> {
    *bufs.g = St::EMPTY;
    *bufs.d = Dv::ZERO;
    *bufs.x = Scratch::ZERO;
    bufs.g.set_rng(&Xoshiro256::from_seed(policy_cost::SEED));
    let decks: [&[u16]; N] = core::array::from_fn(|i| cmdr.decks[i].as_slice());
    let cmds: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&cmdr.commanders[i]));
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &cmdr.book, &mut *bufs.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut bufs.g, &mut bufs.d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: FormatId::Commander as u8,
        };
        commander::start_with(&mut cx, &setup, &cmds, Options { autopay: true })
            .map_err(Error::of("start"))?;
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &cmdr.book, &mut *bufs.x);
    let o = step::<NoJournal, (), St, StoreRng>(&mut bufs.g, &mut bufs.d, &mut (), &mut env)
        .map_err(Error::of("first step"))?;
    match o {
        Outcome::Decision(d) => Ok(d),
        other => Err(Error::at("first step", other)),
    }
}

/// One answer through [`answer_with_names`], with `chars` pulled when the
/// policy needs it (as `policy_cost::ask` does).
#[inline(never)]
fn ask(
    pol: &mut dyn Policy,
    bufs: &mut Buffers,
    book: &RealBook,
    dec: &Decision,
    codes: &[u32],
    cx: &PolCtx,
) -> Result<u16, Error> {
    let chars = if pol.info().needs_chars {
        gx_view::chars::pull(&*bufs.g, &mut *bufs.d, book, &mut *bufs.x)
            .map_err(Error::of("listing_reuse_census: chars pull"))?;
        Some(bufs.d.view())
    } else {
        None
    };
    Ok(answer_with_names(
        pol,
        &mut *bufs.g,
        chars,
        dec,
        codes,
        cx,
        book.choosable_names(),
    ))
}

/// Plays one game under `pol`, counting reuse at every priority decision.
fn census<P: Policy + Copy>(cmdr: &RealCmdr, pol: P) -> Result<Counts, Error> {
    let mut bufs = Buffers::new();
    let mut counts = Counts::zero();
    let mut snaps: [Snap; N] = core::array::from_fn(|_| Snap::zero());
    let mut pols: [P; N] = core::array::from_fn(|s| {
        let mut p = pol;
        p.reset(policy_cost::SEED, s as u8);
        p
    });
    let mut ords = [0u32; N];
    let mut code_buf = [0u32; CODES];
    let mut gens = [0u32; GEN_BITS];
    let book = &cmdr.book;

    let mut o = Outcome::Decision(start_commander(&mut bufs, cmdr)?);
    let mut capped = false;
    while let Outcome::Decision(dec) = o {
        let turn = EmitStore::regions(&mut *bufs.g).turn_plan.turn_no;
        if turn > policy_cost::TURN_CAP {
            break;
        }
        if counts.decisions >= MAX_DECISIONS {
            capped = true;
            break;
        }
        let n = list_codes(&mut bufs, book, &dec, &mut code_buf);
        let codes = &code_buf[..n];
        let s = usize::from(dec.answerer);
        let cx = PolCtx {
            seed: policy_cost::SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] = ords[s].saturating_add(1);
        counts.decisions += 1;
        if dec.kind == DecisionKind::Priority {
            {
                let r = EmitDerived::regions(&mut *bufs.d);
                for (b, g) in gens.iter_mut().enumerate() {
                    *g = r.generation(b);
                }
            }
            counts.priority += 1;
            if n == 1 {
                counts.pass_only += 1;
            }
            let snap = &mut snaps[s];
            if snap.seen {
                let same_list = snap.len == n && snap.codes[..n] == code_buf[..n];
                let mut quiet_all = true;
                let mut quiet_no_turn = true;
                let mut quiet_no_turn_pool = true;
                for (b, (&was, &now)) in snap.gens.iter().zip(gens.iter()).enumerate() {
                    if was == now {
                        continue;
                    }
                    if b != B_CONTROL {
                        quiet_all = false;
                    }
                    if b != B_CONTROL && b != B_TURN {
                        quiet_no_turn = false;
                    }
                    if b != B_CONTROL && b != B_TURN && b != B_POOL {
                        quiet_no_turn_pool = false;
                    }
                }
                counts.same_list += u64::from(same_list);
                if quiet_all {
                    counts.quiet_all += 1;
                    counts.quiet_all_same += u64::from(same_list);
                }
                if quiet_no_turn {
                    counts.quiet_no_turn += 1;
                    counts.quiet_no_turn_same += u64::from(same_list);
                }
                if quiet_no_turn_pool {
                    counts.quiet_no_turn_pool += 1;
                    counts.quiet_no_turn_pool_same += u64::from(same_list);
                }
                if same_list && !quiet_no_turn {
                    counts.moved_n += 1;
                    for (m, (&was, &now)) in counts
                        .moved
                        .iter_mut()
                        .zip(snap.gens.iter().zip(gens.iter()))
                    {
                        *m += u64::from(was != now);
                    }
                }
            }
            snap.codes[..n].copy_from_slice(codes);
            snap.len = n;
            snap.gens = gens;
            snap.seen = true;
        }
        let ans = ask(&mut pols[s], &mut bufs, book, &dec, codes, &cx)?;
        o = {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, book, &mut *bufs.x);
            apply::<NoJournal, (), St, StoreRng>(
                &mut bufs.g,
                &mut bufs.d,
                &mut (),
                &mut env,
                dec.tag,
                ans,
            )
            .map_err(Error::of("apply"))?
        };
    }
    if capped {
        return Err(Error::at(
            "listing_reuse_census: decision cap",
            counts.decisions,
        ));
    }
    match o {
        Outcome::Over | Outcome::Decision(_) => Ok(counts),
        other => Err(Error::at("listing_reuse_census: halt", other)),
    }
}

/// One census row: the count and its share of `of`.
fn row(name: &str, label: &str, n: u64, of: u64, of_what: &str) {
    let share = 100.0 * (n as f64) / (of.max(1) as f64);
    println!("listing_reuse_census ({name}): {label:<32} {n:>8} {share:>6.2}% of {of_what}");
}

/// The game's facet name for `bit`, or its number past the generated names.
fn facet_name(b: usize) -> &'static str {
    NAMES.get(b).copied().unwrap_or("facet")
}

fn report(name: &str, counts: &Counts) {
    row(
        name,
        "decisions",
        counts.decisions,
        counts.decisions,
        "decisions",
    );
    row(
        name,
        "priority decisions",
        counts.priority,
        counts.decisions,
        "decisions",
    );
    let p = counts.priority;
    row(name, "pass-only list", counts.pass_only, p, "priority");
    row(name, "same list", counts.same_list, p, "priority");
    row(name, "quiet_all", counts.quiet_all, p, "priority");
    row(
        name,
        "  quiet_all + same list",
        counts.quiet_all_same,
        p,
        "priority",
    );
    row(name, "quiet_no_turn", counts.quiet_no_turn, p, "priority");
    row(
        name,
        "  quiet_no_turn + same list",
        counts.quiet_no_turn_same,
        p,
        "priority",
    );
    row(
        name,
        "quiet_no_turn_pool",
        counts.quiet_no_turn_pool,
        p,
        "priority",
    );
    row(
        name,
        "  quiet_no_turn_pool + same list",
        counts.quiet_no_turn_pool_same,
        p,
        "priority",
    );
    // The 10 facets that move most often where the list repeats but
    // timing alone is not the whole story (silence about `TURN` failed).
    row(
        name,
        "moved: same list, not quiet_no_turn",
        counts.moved_n,
        p,
        "priority",
    );
    let mut left = counts.moved;
    for _ in 0..10 {
        let mut pick: Option<usize> = None;
        for (b, &m) in left.iter().enumerate() {
            if m == 0 {
                continue;
            }
            if pick.is_none_or(|q: usize| m > left[q]) {
                pick = Some(b);
            }
        }
        let Some(b) = pick else { break };
        let m = left[b];
        left[b] = 0;
        let share = 100.0 * (m as f64) / (counts.moved_n.max(1) as f64);
        println!(
            "listing_reuse_census ({name}):   moved {:>2} {:<14} {m:>8} {share:>6.2}% of moved",
            b,
            facet_name(b)
        );
    }
}

fn census_game<P: Policy + Copy>(name: &str, pol: P) {
    let cmdr = match real_cmdr::load_fixed() {
        Ok(c) => c,
        Err(gx_bench::real::Missing::Absent) => {
            println!(
                "listing_reuse_census ({name}): SKIP: {}",
                gx_front::ogram::ABSENT
            );
            return;
        }
        Err(e) => panic!("listing_reuse_census ({name}): real cards: {e:?}"),
    };
    let counts = census(&cmdr, pol)
        .unwrap_or_else(|e| panic!("listing_reuse_census ({name}): {}: {}", e.at, e.what));
    report(name, &counts);
    assert!(
        counts.decisions > 0,
        "listing_reuse_census ({name}): zero decisions"
    );
}

/// The reuse census (D-IL1): how often a seat's priority listing, and the
/// facet generations it is read from, repeat the seat's previous priority
/// decision. A report: it prints and asserts no hit rate.
#[test]
#[ignore]
fn listing_reuse_census() {
    census_game("heuristic", Heuristic::new());
    census_game("random", Random);
}
