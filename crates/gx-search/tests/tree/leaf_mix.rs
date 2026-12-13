//! (u) The evaluator (`gx_search::eval`, `Config::leaf = Leaf::Mix`, C21): its
//! signals read through the searching seat's `SeatView` of the world, the
//! fixed mixer and shares.
//!
//! - With the default spec it is `Leaf::Played` bit for bit, for every seat as
//!   the searching one, on every fixture root and every position the base
//!   policy plays through from the first one; a spec holding the plain or the
//!   counted row is that row's leaf, and the default spec (which lists `mana`
//!   at 3 since the leaf-mana flip, C38a) and one holding the played row with
//!   `mana` at 0 are those rows' leaves, at positions where seats hold mana
//!   sources.
//! - A tree and a flat search under `Leaf::Mix` give the `Outcome` of the same
//!   search under `Leaf::Played` (same choice, same visits, same values) at
//!   every root and seed here, on the true root and on one with the hidden
//!   identities permuted (`tree/fair.rs`'s `P(R)`), where the `Mix` outcome
//!   does not move; a second tree run allocates nothing.

use gx_alloc::check;
use gx_core::control::{Env, Outcome as Step, StoreRng, apply};
use gx_policy::{Ctx as PolCtx, Heuristic, answer_with_names};
use gx_search::determinise::{Dv, St};
use gx_search::eval::{Evaluator, Signal, Spec};
use gx_search::sim::leaf::{Leaf, Weights, signals, value_with};
use gx_search::sim::{Config, Never, Root, SEATS, SearchCtx, flat};
use gx_search::tree::Searcher;
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::play::scratch::Scratch;
use gx_view::ce::part::Program;

use super::{perm, roots};

const SEEDS: [u64; 2] = [super::SEED, 0x5eed_4444];
const SIMS: u32 = 32;

/// A spec over every signal with the row `w` written out.
fn spec(w: Weights) -> Evaluator {
    let mut s = Spec::DEFAULT;
    let row = [
        w.life,
        w.hand,
        w.permanents,
        w.stats,
        w.commander,
        w.stack,
        w.mana,
    ];
    s.set_signals(&Signal::ALL).expect("every signal");
    s.set_weights(&row).expect("one weight each");
    s.check().expect("one weight per signal");
    s.resolve()
}

/// The played row with mana sources weighed 0, as before the leaf-mana flip
/// (C38a).
const MANA: Weights = Weights {
    mana: 0,
    ..Weights::PLAYED
};

/// `(leaf, evaluator)` pairs that must agree.
fn pairs() -> [(Leaf, Evaluator); 5] {
    [
        (Leaf::Played, Evaluator::default()),
        (Leaf::Played, spec(Weights::PLAYED)),
        (Leaf::Plain, spec(Weights::PLAIN)),
        (Leaf::Weighted(Weights::COUNTED), spec(Weights::COUNTED)),
        (Leaf::Weighted(MANA), spec(MANA)),
    ]
}

/// Whether some seat holds a mana source at `(g, d)`.
fn sources_at(g: &St, d: &Dv, program: &dyn Program) -> bool {
    let (g, mut d) = (Box::new(*g), Box::new(*d));
    let mut x = Box::new(Scratch::ZERO);
    signals(&g, &mut d, program, &mut x)
        .mana
        .iter()
        .any(|&n| n > 0)
}

/// Compares every pair at `(g, d)` for every searching seat, on copies.
fn check_at(g: &St, d: &Dv, program: &dyn Program, at: &str) {
    for (leaf, mut ev) in pairs() {
        let (g1, mut d1) = (Box::new(*g), Box::new(*d));
        let mut x = Box::new(Scratch::ZERO);
        let want = value_with(&g1, &mut d1, program, &mut x, leaf);
        for seat in 0..SEATS as u8 {
            let (mut g2, mut d2) = (Box::new(*g), Box::new(*d));
            let mut x = Box::new(Scratch::ZERO);
            let got = ev.value(&mut g2, &mut d2, program, &mut x, seat);
            assert_eq!(got, want, "{at}: {leaf:?}, seat {seat}");
        }
    }
}

/// (u) The default evaluator is the played leaf, and a written row is its
/// leaf, at every position here.
#[test]
fn the_evaluator_is_the_played_leaf_shard_e() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut seen = 0u32;
    let mut spells = 0u32;
    let mut sources = 0u32;
    for r in fx.all() {
        check_at(&r.g, &r.d, fx.program(), &r.label);
        sources += u32::from(sources_at(&r.g, &r.d, fx.program()));
        seen += 1;
    }
    let Some(start) = fx.roots.first() else {
        return;
    };
    let (mut g, mut d) = (Box::new(*start.g), Box::new(*start.d));
    let mut x = Box::new(Scratch::ZERO);
    let mut buf = [0u32; 1024];
    let mut pols = [Heuristic::new(); roots::N];
    let mut ords = [0u32; roots::N];
    let mut dec = start.dec;
    for n_dec in 0..600u32 {
        let n = roots::list_codes(&mut x, &mut g, &mut d, fx.program(), &dec, &mut buf);
        let s = usize::from(dec.answerer);
        let pcx = PolCtx {
            seed: super::SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn: EmitStore::regions(&mut *g).turn_plan.turn_no,
        };
        ords[s] = ords[s].saturating_add(1);
        let chars = gx_view::chars::pull(&*g, &mut *d, &fx.cmdr.book, &mut *x)
            .ok()
            .map(|_| gx_view::derive::Buffer::view(&*d));
        let names = fx.cmdr.book.choosable_names();
        let ans = answer_with_names(&mut pols[s], &mut *g, chars, &dec, &buf[..n], &pcx, names);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, fx.program(), &mut *x);
        match apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, ans)
        {
            Ok(Step::Decision(nd)) => dec = nd,
            _ => break,
        }
        check_at(&g, &d, fx.program(), &format!("played@{n_dec}"));
        sources += u32::from(sources_at(&g, &d, fx.program()));
        if !g.zone_slots(gx_state::zone::stack(SEATS)).is_empty() {
            spells += 1;
        }
        seen += 1;
    }
    assert!(seen > 100, "only {seen} positions were compared");
    assert!(spells > 0, "no position had an object on the stack");
    assert!(sources > 0, "no position had a mana source");
    println!(
        "C21: {seen} positions x {SEATS} seats compared ({spells} with a stack, {sources} with a mana source)"
    );
}

/// (u) A search under `Leaf::Mix` is the search under `Leaf::Played`, and its
/// outcome does not move with what the searching seat cannot see.
#[test]
fn a_mix_search_is_the_played_search_shard_f() {
    let _g = super::GATE.write().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let played = Config {
        sims: SIMS,
        ..Config::DEFAULT
    };
    let mix = Config {
        leaf: Leaf::Mix,
        ..played
    };
    let ev = Evaluator::default();
    let mut tree = Searcher::new(fx.program()).with_eval(ev.clone());
    let mut fl = flat::Searcher::new(fx.program()).with_eval(ev);
    let d = perm::fresh();
    let mut runs = 0;
    for (i, r) in fx.all().enumerate() {
        let hidden = perm::perturb(&r.g, r.dec.answerer, 0);
        for &seed in &SEEDS {
            let cx = SearchCtx { seed };
            let at = format!("root {i} ({}), seed {seed:#x}", r.label);
            let root = Root::new(&r.g, &d, fx.program(), r.dec, &r.codes);
            let want = tree.run(&root, &cx, &played, &mut Never);
            let armed = check::arm();
            let got = tree.run(&root, &cx, &mix, &mut Never);
            assert_eq!(armed.disarm(), 0, "{at}: a mix run allocated");
            assert!(got.searched, "{at}: not searched");
            assert_eq!(got, want, "{at}: tree");
            let f = fl.run(&root, &cx, &mix, &mut Never);
            assert_eq!(f, fl.run(&root, &cx, &played, &mut Never), "{at}: flat");
            let root = Root::new(&hidden, &d, fx.program(), r.dec, &r.codes);
            assert_eq!(tree.run(&root, &cx, &mix, &mut Never), got, "{at}: P(R)");
            runs += 1;
        }
    }
    println!("C21: {runs} roots x seeds, tree and flat, Mix = Played");
}
