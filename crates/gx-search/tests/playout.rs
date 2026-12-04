//! `playout`: the planner loop over roots of one real four-seat Commander
//! game, played by `gx_policy::Random` at seed 3 (the game of
//! `policy_random@4`).
//!
//! A root is taken at a decision outside the mulligan round: the undo buffer
//! a `Mark` child writes cannot hold a mulligan round's rollouts (each
//! re-shuffled library stages its order, CR 103.5), so a mark child stalls
//! there and the two children would not be the same game.
//!
//! Roots are taken every [`EVERY`] decisions when the decision poses at least
//! two options, at most [`ROOTS`] of them. The planner's `rollout` is `Random`
//! too, at a seed of the planner's own, so a plan is a pure function of
//! `(root, cfg)`: the two children make the same game, which is what the
//! checks here hold.

gx_alloc::install!();

use gx_bench::real::Missing;
use gx_bench::real_cmdr::{self, RealCmdr};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, commander, step,
};
use gx_core::legal;
use gx_policy::{Ctx as PolCtx, Random, answer_with_names};
use gx_prog::format::FormatId;
use gx_search::playout::{Cfg, Child, POT, Plan, Planner, Root};
use gx_state::event::{EmitStore, Event, emit};
use gx_state::fork::n4 as fk;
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
/// A hard cap so an unexpected loop cannot hang the test.
const MAX_DECISIONS: u64 = 200_000;
/// Every this many decisions, a decision with two or more options is a root.
const EVERY: u64 = 50;
/// At most this many roots.
const ROOTS: usize = 8;
/// The planner's own seed.
const PLAN_SEED: u64 = 0x5eed_0000_0001;
/// The plan these checks use.
fn plan_cfg(child: Child) -> Cfg {
    Cfg {
        sims_per_option: 4,
        horizon: 32,
        max_options: 8,
        seed: PLAN_SEED,
        child,
    }
}

/// One root: the position, its posed decision and its legal list.
struct RootData {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    dec: Decision,
    codes: Vec<u32>,
}

/// The game and its roots.
struct Game {
    cmdr: RealCmdr,
    roots: Vec<RootData>,
}

/// The decision's legal list into `out`, returning its length: the posed
/// list when the `Scratch` holds it, else a listing.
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

impl Game {
    /// The game and its roots, or `None` when the card release is absent.
    fn build() -> Option<Self> {
        Self::build_with(false, ROOTS)
    }

    /// As [`Self::build`], taking at most `cap` roots and, when `mulligan`,
    /// roots in the mulligan round too.
    fn build_with(mulligan: bool, cap: usize) -> Option<Self> {
        let cmdr = match real_cmdr::load_fixed() {
            Ok(c) => c,
            Err(Missing::Absent) => {
                eprintln!("playout: SKIP: {}", gx_front::ogram::ABSENT);
                return None;
            }
            Err(Missing::Broken(why)) => panic!("playout: card release: {why}"),
        };
        let mut roots = Vec::new();
        {
            let mut g = Box::new(St::EMPTY);
            let mut d = Box::new(Dv::ZERO);
            let mut x = Box::new(Scratch::ZERO);
            g.set_rng(&Xoshiro256::from_seed(SEED));
            let book = &cmdr.book;
            let decks: [&[u16]; N] = core::array::from_fn(|i| cmdr.decks[i].as_slice());
            let cmds: [&[u16]; N] =
                core::array::from_fn(|i| core::slice::from_ref(&cmdr.commanders[i]));
            let first = {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, book, &mut *x);
                let mut log = ();
                let mut cx =
                    Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
                let setup = Setup {
                    decks: &decks,
                    life: 40,
                    format: FormatId::Commander as u8,
                };
                commander::start_with(&mut cx, &setup, &cmds, Options { autopay: true })
                    .expect("playout: start");
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, book, &mut *x);
                match step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env) {
                    Ok(Outcome::Decision(o)) => o,
                    other => panic!("playout: first step: {other:?}"),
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
                if turn > TURN_CAP || decisions >= MAX_DECISIONS || roots.len() >= cap {
                    break;
                }
                let n = list_codes(&mut x, &mut g, &mut d, book, &dec, &mut code_buf);
                // No root in the mulligan round: see this file's header.
                if decisions >= next
                    && dec.count >= 2
                    && (mulligan || dec.kind != DecisionKind::Mulligan)
                {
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
                    Err(e) => panic!("playout: apply: {e:?}"),
                };
                decisions += 1;
            }
        }
        assert!(
            !roots.is_empty(),
            "the game posed no decision with two or more options"
        );
        Some(Self { cmdr, roots })
    }

    /// Plans every root, in order, writing each root's re-posed decision back
    /// (a `Mark` plan re-poses it).
    fn plan_all(&mut self, planner: &mut Planner, cfg: &Cfg) -> Vec<Plan> {
        let program: &dyn Program = &self.cmdr.book;
        self.roots
            .iter_mut()
            .map(|r| {
                let mut root =
                    Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
                let plan = planner.plan(&mut root, cfg, &Random).expect("plan");
                r.dec = root.dec();
                plan
            })
            .collect()
    }
}

#[test]
fn same_inputs_give_the_same_plan() {
    let Some(mut game) = Game::build() else {
        return;
    };
    for child in [Child::Fork, Child::Mark] {
        let cfg = plan_cfg(child);
        let mut planner = Planner::new();
        let first = game.plan_all(&mut planner, &cfg);
        let again = game.plan_all(&mut planner, &cfg);
        assert_eq!(first, again, "{child:?}: the same planner, twice");
        let mut fresh = Planner::new();
        let elsewhere = game.plan_all(&mut fresh, &cfg);
        assert_eq!(first, elsewhere, "{child:?}: a fresh planner");
        for (i, p) in first.iter().enumerate() {
            assert!(p.sims > 0, "{child:?} root {i}: no simulations");
            assert!(p.decisions > 0, "{child:?} root {i}: no rollouts");
            assert_eq!(p.stalled, 0, "{child:?} root {i}: stalled simulations");
        }
    }
}

#[test]
fn fork_and_mark_play_the_same_game() {
    let Some(mut game) = Game::build() else {
        return;
    };
    let mut planner = Planner::new();
    // A fork never writes the root, so the mark plan starts from the same
    // positions the fork plan did.
    let fork = game.plan_all(&mut planner, &plan_cfg(Child::Fork));
    let mark = game.plan_all(&mut planner, &plan_cfg(Child::Mark));
    assert_eq!(fork.len(), mark.len(), "one plan per root");
    for (i, (f, m)) in fork.iter().zip(&mark).enumerate() {
        assert_eq!(f.stalled, 0, "root {i}: fork stalled");
        assert_eq!(f, m, "root {i}: the two children are the same game");
    }
}

#[test]
fn a_plan_leaves_the_root_store_as_it_found_it() {
    let Some(mut game) = Game::build() else {
        return;
    };
    let mut planner = Planner::new();
    let program: &dyn Program = &game.cmdr.book;
    for child in [Child::Fork, Child::Mark] {
        let cfg = plan_cfg(child);
        for (i, r) in game.roots.iter_mut().enumerate() {
            let before = Box::new(*r.g);
            let before_d = Box::new(*r.d);
            let before_dec = r.dec;
            let options = usize::from(r.dec.count).min(8).min(r.codes.len());
            let mut root =
                Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
            let plan = planner.plan(&mut root, &cfg, &Random).expect("plan");
            r.dec = root.dec();
            assert_eq!(plan.sims, 4 * options as u32, "{child:?} root {i}: sims");
            assert!(
                fk::live_eq(&before, &r.g),
                "{child:?} root {i}: the root store came back changed"
            );
            // A rollback restores the store's bytes, not `derived`'s dirty bits
            // and generations (it re-derives), so a mark child's `derived` is
            // compared by the decision and legal list below instead.
            if child == Child::Fork {
                assert!(*before_d == *r.d, "{child:?} root {i}: derived changed");
            }
            let again = Decision {
                tag: before_dec.tag,
                ..r.dec
            };
            assert_eq!(again, before_dec, "{child:?} root {i}: decision fields");
            let mut codes = [0u32; 1024];
            let n = list_codes(&mut r.x, &mut r.g, &mut r.d, program, &r.dec, &mut codes);
            assert_eq!(&codes[..n], &r.codes[..], "{child:?} root {i}: legal list");
        }
    }
}

#[test]
fn plan_allocates_nothing() {
    let Some(mut game) = Game::build() else {
        return;
    };
    let mut planner = Planner::new();
    let program: &dyn Program = &game.cmdr.book;
    for child in [Child::Fork, Child::Mark] {
        let cfg = plan_cfg(child);
        for (i, r) in game.roots.iter_mut().enumerate() {
            let mut root =
                Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
            let armed = gx_alloc::check::arm();
            let plan = planner.plan(&mut root, &cfg, &Random);
            let unscoped = armed.disarm();
            plan.expect("plan");
            r.dec = root.dec();
            assert_eq!(unscoped, 0, "{child:?} root {i}: plan allocated");
        }
    }
}

/// The first root of the game, taken in the mulligan round, planned with a
/// mark child: the mark buffer cannot hold the rollouts (each re-shuffled
/// library stages its order, CR 103.5), so simulations stall.
#[test]
fn a_stalled_simulation_is_counted_and_not_scored() {
    let Some(mut game) = Game::build_with(true, 1) else {
        return;
    };
    assert_eq!(game.roots[0].dec.kind, DecisionKind::Mulligan);
    let mut planner = Planner::new();
    let program: &dyn Program = &game.cmdr.book;
    let r = &mut game.roots[0];
    let cfg = Cfg {
        sims_per_option: 32,
        ..plan_cfg(Child::Mark)
    };
    let before = Box::new(*r.g);
    let mut root = Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
    let mark = planner.plan(&mut root, &cfg, &Random).expect("plan");
    r.dec = root.dec();
    assert!(mark.stalled > 0, "the mulligan root stalls a mark child");
    let scored: u32 = mark.scored.iter().sum();
    assert_eq!(
        scored + mark.stalled,
        mark.sims,
        "every simulation is one or the other"
    );
    // A stalled simulation leaves no leaf behind: with the fork child (no
    // capacity bound) nothing stalls, and a scored option's leaf count
    // matches its simulations.
    for (i, n) in mark.scored.iter().enumerate() {
        if *n == 0 {
            assert_eq!(mark.value[i], [0; N], "option {i}: unscored but valued");
        }
    }
    assert!(
        fk::live_eq(&before, &r.g),
        "a stalled plan restores the root"
    );
    let mut root = Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
    let fork = planner
        .plan(&mut root, &plan_cfg(Child::Fork), &Random)
        .expect("plan");
    assert_eq!(fork.stalled, 0, "a fork child never stalls here");
    assert_eq!(fork.scored.iter().sum::<u32>(), fork.sims);
}

/// Option `i`'s `j`th simulation sees the same stream as option `k`'s.
#[test]
fn options_at_the_same_simulation_see_the_same_stream() {
    use gx_encode::{Pending, SeatView};
    use gx_policy::{Info, Policy, Tier};
    use std::cell::RefCell;
    use std::rc::Rc;

    static INFO: Info = Info {
        name: "seed-recorder",
        tier: Tier::Baseline,
        needs_autopay: true,
        needs_chars: false,
        memory_bytes: 0,
    };
    #[derive(Clone)]
    struct Rec(Rc<RefCell<Vec<u64>>>);
    impl Policy for Rec {
        fn info(&self) -> &'static Info {
            &INFO
        }
        fn reset(&mut self, _seed: u64, _seat: u8) {}
        fn choose(&mut self, _v: &SeatView<'_>, _p: &Pending<'_>, cx: &PolCtx) -> u16 {
            if cx.ordinal == 0 {
                self.0.borrow_mut().push(cx.seed);
            }
            0
        }
    }

    let Some(mut game) = Game::build() else {
        return;
    };
    let program: &dyn Program = &game.cmdr.book;
    let mut planner = Planner::new();
    let sims = 3u16;
    let cfg = Cfg {
        sims_per_option: sims,
        horizon: 1,
        ..plan_cfg(Child::Fork)
    };
    let r = game
        .roots
        .iter_mut()
        .find(|r| r.dec.count >= 2 && r.codes.len() >= 2)
        .expect("a root with two options");
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut root = Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
    planner
        .plan(&mut root, &cfg, &Rec(Rc::clone(&seen)))
        .expect("plan");
    let seen = seen.borrow();
    let n = usize::from(sims);
    assert!(
        seen.len() >= 2 * n,
        "two options were rolled out: {}",
        seen.len()
    );
    for j in 0..n {
        assert_eq!(
            seen[j],
            seen[n + j],
            "simulation {j}: option 0 and 1 differ"
        );
        assert_eq!(
            seen[j],
            gx_policy::seed::stream(cfg.seed, gx_policy::seed::tag::SIMULATION, j as u64)
        );
    }
    assert_ne!(seen[0], seen[1], "simulations differ from each other");
}

/// Takes every seat to the given life through the engine and plans the first
/// root with a fork child.
fn plan_with_life(game: &mut Game, life: [i32; N], horizon: u32) -> Plan {
    let program: &dyn Program = &game.cmdr.book;
    let mut planner = Planner::new();
    let r = &mut game.roots[0];
    // Lose the life through the engine's own event, so the seat's state-based
    // check (CR 704.5a) is a candidate at the next priority.
    for (s, l) in life.into_iter().enumerate() {
        let lost = u32::try_from(r.g.seats[s].life - l).unwrap_or(0);
        if lost > 0 {
            let ev = Event::lose_life(0, s as u8, lost, 0);
            emit::<NoJournal, (), St>(&mut r.g, &mut r.d, &mut (), &ev, &[]).expect("lose life");
        }
    }
    let cfg = Cfg {
        horizon,
        ..plan_cfg(Child::Fork)
    };
    let mut root = Root::clairvoyant(&mut r.g, &mut r.d, &mut r.x, program, r.dec, &r.codes);
    planner.plan(&mut root, &cfg, &Random).expect("plan")
}

#[test]
fn a_playout_that_ends_the_game_scores_the_winner() {
    let Some(mut game) = Game::build() else {
        return;
    };
    // CR 704.5a: three seats at 0 life lose at the next check; the last seat
    // standing wins (CR 104.2a).
    let p = plan_with_life(&mut game, [40, 0, 0, 0], 8);
    assert_eq!(p.stalled, 0);
    assert_eq!(p.ended, p.sims, "every playout ends the game");
    for i in 0..usize::from(game.roots[0].dec.count).min(8) {
        assert_eq!(
            p.value[i],
            [POT * i64::from(p.scored[i]), 0, 0, 0],
            "option {i}: seat 0 takes the pot each time"
        );
    }
}

#[test]
fn a_playout_that_draws_splits_the_pot() {
    let Some(mut game) = Game::build() else {
        return;
    };
    // CR 104.4a: every seat losing at once is a draw (D-SEARCH9: the pot is
    // split evenly among the seats).
    let p = plan_with_life(&mut game, [0, 0, 0, 0], 8);
    assert_eq!(p.stalled, 0);
    assert_eq!(p.ended, p.sims, "every playout ends the game");
    for i in 0..usize::from(game.roots[0].dec.count).min(8) {
        let each = POT / 4 * i64::from(p.scored[i]);
        assert_eq!(p.value[i], [each; N], "option {i}");
    }
}

#[test]
fn a_seat_that_leaves_in_a_playout_scores_zero() {
    let Some(mut game) = Game::build() else {
        return;
    };
    // CR 800.4a: seat 3 loses at the next check and leaves; the game goes on
    // among the other three, so the leaf is a life split with `0` for seat 3.
    let p = plan_with_life(&mut game, [20, 20, 20, 0], 8);
    assert_eq!(p.stalled, 0);
    assert_eq!(p.ended, 0, "three seats are still in");
    for i in 0..usize::from(game.roots[0].dec.count).min(8) {
        assert_eq!(p.value[i][3], 0, "option {i}: the seat that left scores 0");
        let each = 20 * POT / 60 * i64::from(p.scored[i]);
        assert_eq!(p.value[i][..3], [each; 3], "option {i}: a life split");
    }
}

/// D-SEARCH8: the clairvoyant planner is reachable only from this crate: no
/// other crate may depend on `gx-search` until determinised worlds exist.
#[test]
fn no_seat_or_host_crate_depends_on_the_clairvoyant_planner() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for e in std::fs::read_dir(crates).expect("crates dir").flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name == "gx-search" {
            continue;
        }
        let Ok(toml) = std::fs::read_to_string(e.path().join("Cargo.toml")) else {
            continue;
        };
        assert!(!toml.contains("gx-search"), "{name} depends on gx-search");
    }
}
