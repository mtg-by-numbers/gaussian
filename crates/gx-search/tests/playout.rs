//! `playout`: the planner loop over roots of one real four-seat Commander
//! game, played by `gx_policy::Random` at seed 3 (the game of
//! `policy_random@4`).
//!
//! A root is taken at a decision outside the mulligan round: the undo buffer
//! a `Mark` child writes cannot hold a mulligan round's rollouts (each
//! re-shuffled library stages its order, CR 103.5), so a mark child stalls
//! there and the two children would not be the same game. The bench's search
//! sim takes its roots at common decisions for the same reason.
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
use gx_search::playout::{Cfg, Child, Plan, Planner, Root};
use gx_state::event::EmitStore;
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
                let mut root = Root {
                    g: &mut r.g,
                    d: &mut r.d,
                    x: &mut r.x,
                    program,
                    dec: r.dec,
                    codes: &r.codes,
                };
                let plan = planner.plan(&mut root, cfg, &Random);
                r.dec = root.dec;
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
            let options = usize::from(r.dec.count).min(8).min(r.codes.len());
            let mut root = Root {
                g: &mut r.g,
                d: &mut r.d,
                x: &mut r.x,
                program,
                dec: r.dec,
                codes: &r.codes,
            };
            let plan = planner.plan(&mut root, &cfg, &Random);
            r.dec = root.dec;
            assert_eq!(plan.sims, 4 * options as u32, "{child:?} root {i}: sims");
            assert!(
                fk::live_eq(&before, &r.g),
                "{child:?} root {i}: the root store came back changed"
            );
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
            let mut root = Root {
                g: &mut r.g,
                d: &mut r.d,
                x: &mut r.x,
                program,
                dec: r.dec,
                codes: &r.codes,
            };
            let armed = gx_alloc::check::arm();
            let _plan = planner.plan(&mut root, &cfg, &Random);
            let unscoped = armed.disarm();
            r.dec = root.dec;
            assert_eq!(unscoped, 0, "{child:?} root {i}: plan allocated");
        }
    }
}
