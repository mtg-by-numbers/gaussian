//! (t) `Config::skip_pass` (SRCH-S1): a priority point outside a main phase
//! with an empty stack where the base policy passes is played, not searched,
//! by the tree and the flat strategy alike; off, nothing moves.
//!
//! The predicate (`walk::skippable`) is checked against a second reading of
//! the same rule over a whole played game, with witnesses for every clause,
//! so a predicate that drops one (the stack-empty clause in particular) fails.

use gx_core::control::game::{Options, Setup};
use gx_core::control::step::id as step_id;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, commander, step,
};
use gx_core::legal::operand::{Action, decode};
use gx_policy::{Ctx as PolCtx, Heuristic, answer_with_names};
use gx_prog::format::FormatId;
use gx_search::sim::walk::skippable;
use gx_search::sim::{Config, Never, Root, SearchCtx, flat};
use gx_search::tree::Searcher;
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;
use gx_view::ce::part::Program;

use super::roots::{self, Dv, N, St};
use super::{SEED, outcome};

/// `Config` at `sims` simulations with `skip_pass` as given.
fn cfg(sims: u32, skip: bool) -> Config {
    Config {
        sims,
        skip_pass: skip,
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

/// What a played game's priority decisions held, by clause of the rule.
#[derive(Default, Debug)]
struct Seen {
    /// Priority decisions where the base answer is a pass.
    passes: u32,
    /// Of those, in a main phase, with an empty stack (must not be skipped).
    main_empty: u32,
    /// Of those, outside a main phase with something on the stack (must not
    /// be skipped: the stack-empty clause).
    stacked: u32,
    /// Of those, outside a main phase with an empty stack (skipped).
    skipped: u32,
    /// Priority decisions where the base answer is not a pass.
    acts: u32,
}

/// The rule, read a second way: the step is read from the turn plan's cursor
/// against the two main ids, the stack from its zone segment.
fn expected(g: &mut St, dec: &Decision, codes: &[u32], base: u16) -> (bool, bool, bool) {
    let pass = decode(codes[usize::from(base)]) == Action::Pass;
    let r = g.regions();
    let main = matches!(r.turn_plan.cursor, step_id::MAIN1 | step_id::MAIN2);
    let empty = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty();
    let want = dec.kind == DecisionKind::Priority && pass && !main && empty;
    (want, main, empty)
}

/// Plays a game with the base policy at every seat and checks the predicate
/// at every priority decision.
fn scan(fx: &roots::Fixture) -> Seen {
    let cmdr = &fx.cmdr;
    let book = &cmdr.book;
    let mut x = Box::new(Scratch::ZERO);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    g.set_rng(&Xoshiro256::from_seed(3));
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
        commander::start_with(&mut cx, &setup, &cmds, Options { autopay: true }).expect("start");
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        match step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env) {
            Ok(Outcome::Decision(o)) => o,
            other => panic!("first step: {other:?}"),
        }
    };
    let mut pols = [Heuristic::new(); N];
    let mut ords = [0u32; N];
    let mut buf = [0u32; 1024];
    let mut seen = Seen::default();
    let mut o = Outcome::Decision(first);
    let mut decisions = 0u32;
    while let Outcome::Decision(dec) = o {
        let turn = EmitStore::regions(&mut *g).turn_plan.turn_no;
        if turn > 16 || decisions >= 6000 {
            break;
        }
        let n = roots::list_codes(&mut x, &mut g, &mut d, book, &dec, &mut buf);
        let list = &buf[..n];
        let s = usize::from(dec.answerer);
        let cx = PolCtx {
            seed: 3,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] += 1;
        let chars = match gx_view::chars::pull(&*g, &mut *d, book, &mut *x) {
            Ok(_) => Some(gx_view::derive::Buffer::view(&*d)),
            Err(_) => None,
        };
        let ans = answer_with_names(
            &mut pols[s],
            &mut *g,
            chars,
            &dec,
            list,
            &cx,
            book.choosable_names(),
        );
        if dec.kind == DecisionKind::Priority && !list.is_empty() {
            let (want, main, empty) = expected(&mut g, &dec, list, ans);
            let got = skippable(&mut g, &dec, list, ans);
            assert_eq!(got, want, "decision {decisions}: the predicate moved");
            if decode(list[usize::from(ans)]) == Action::Pass {
                seen.passes += 1;
                seen.main_empty += u32::from(main && empty);
                seen.stacked += u32::from(!main && !empty);
                seen.skipped += u32::from(got);
            } else {
                seen.acts += 1;
            }
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        o = apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, ans)
            .expect("apply");
        decisions += 1;
    }
    seen
}

/// The predicate holds every clause over a played game: a pass in a main
/// phase, a pass over a stacked object and a non-pass answer are each
/// not skippable, a pass outside a main phase with an empty stack is.
#[test]
fn skip_pass_predicate_holds_every_clause() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let seen = scan(&fx);
    assert!(seen.main_empty > 0, "no main-phase pass: {seen:?}");
    assert!(
        seen.stacked > 0,
        "no pass outside a main phase over a stacked object: the stack clause is unproven: {seen:?}"
    );
    assert!(seen.skipped > 0, "no skippable pass: {seen:?}");
    assert!(seen.acts > 0, "no non-pass answer: {seen:?}");
    eprintln!("skip: (t) {seen:?}");
}

/// With the arm on, both strategies play points instead of searching them;
/// with it off, `skipped` stays zero.
#[test]
fn skip_pass_skips_points_in_tree_and_flat() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tree = Searcher::new(fx.program());
    let mut fl = flat::Searcher::new(fx.program());
    let (mut t_on, mut f_on) = (0u64, 0u64);
    for (i, r) in fx.all().enumerate() {
        let off = outcome(&mut tree, r, fx.program(), SEED, &cfg(100, false));
        assert_eq!(
            off.skipped, 0,
            "root {i} ({}): skipped with it off",
            r.label
        );
        let on = outcome(&mut tree, r, fx.program(), SEED, &cfg(100, true));
        t_on += u64::from(on.skipped);
        let foff = flat_outcome(&mut fl, r, fx.program(), SEED, &cfg(100, false));
        assert_eq!(foff.skipped, 0, "root {i} ({}): flat: skipped off", r.label);
        let fon = flat_outcome(&mut fl, r, fx.program(), SEED, &cfg(100, true));
        f_on += u64::from(fon.skipped);
        assert_eq!(fon.failures(), 0, "root {i} ({}): flat: {fon:?}", r.label);
    }
    assert!(t_on > 0, "the tree skipped no point");
    assert!(f_on > 0, "the flat strategy skipped no point");
}

/// The default and an explicit `skip_pass: false` give the same outcome, tree
/// and flat.
#[test]
fn skip_pass_off_is_unchanged() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let today = Config {
        sims: 48,
        ..Config::DEFAULT
    };
    assert_eq!(today, cfg(48, false), "the default is the arm off");
    let mut tree = Searcher::new(fx.program());
    let mut fl = flat::Searcher::new(fx.program());
    for (i, r) in fx.all().enumerate() {
        let a = outcome(&mut tree, r, fx.program(), SEED, &cfg(48, false));
        let b = outcome(&mut tree, r, fx.program(), SEED, &today);
        assert_eq!(a, b, "root {i} ({}): the arm off moved", r.label);
        let fa = flat_outcome(&mut fl, r, fx.program(), SEED, &cfg(48, false));
        let fb = flat_outcome(&mut fl, r, fx.program(), SEED, &today);
        assert_eq!(fa, fb, "root {i} ({}): flat: the arm off moved", r.label);
    }
}

/// Report only: `skip_pass` false/true x 100 and 400 simulations over the
/// fixture roots and four seeds: the searching seat's node count, mean max
/// depth, points skipped, and agreement with the default 1,600-simulation
/// reference.
///
/// By hand: `cargo test --release -p gx-search --test tree skip_pass_report --
/// --ignored --nocapture`.
#[test]
#[ignore = "report: run with --ignored --nocapture; the lane's PR body carries its table"]
fn skip_pass_report() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let all: Vec<&roots::Root> = fx.all().collect();
    let mut s = Searcher::new(fx.program());
    let mut reference: Vec<u16> = Vec::with_capacity(4 * all.len());
    for k in 0..4 {
        for r in &all {
            reference.push(outcome(&mut s, r, fx.program(), SEED + k, &cfg(1600, false)).choice);
        }
    }
    eprintln!("skip: (t) report — skip_pass  sims  agree  depth  own-nodes  nodes  skipped");
    for skip in [false, true] {
        for sims in [100u32, 400] {
            let (mut agree, mut runs, mut depth) = (0u32, 0u32, 0u64);
            let (mut own, mut nodes, mut skipped) = (0u64, 0u64, 0u64);
            for k in 0..4 {
                for (i, r) in all.iter().enumerate() {
                    let o = outcome(&mut s, r, fx.program(), SEED + k, &cfg(sims, skip));
                    agree += u32::from(o.choice == reference[k as usize * all.len() + i]);
                    runs += 1;
                    depth += u64::from(o.max_depth);
                    skipped += u64::from(o.skipped);
                    let (t, seat) = (s.tree(), r.dec.answerer);
                    own += (0..t.len()).filter(|&n| t.node(n).seat == seat).count() as u64;
                    nodes += u64::from(t.len());
                }
            }
            eprintln!(
                "skip: (t) {skip} {sims} {agree}/{runs} {:.1} {} {} {}",
                depth as f64 / f64::from(runs),
                own / u64::from(runs),
                nodes / u64::from(runs),
                skipped / u64::from(runs)
            );
            assert!(runs > 0, "the report ran nothing");
        }
    }
}
