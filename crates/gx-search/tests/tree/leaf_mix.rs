//! (u) The evaluator (`gx_search::eval`, C21): its six signals read through
//! the searching seat's `SeatView` of the world, the fixed mixer and shares.
//! With the default spec it is `Leaf::Played` bit for bit, for every seat as
//! the searching one, on every fixture root and every position the base
//! policy plays through from the first one; a spec holding the plain or the
//! counted row is that row's leaf.

use gx_core::control::{Env, Outcome as Step, StoreRng, apply};
use gx_policy::{Ctx as PolCtx, Heuristic, answer_with_names};
use gx_search::determinise::{Dv, St};
use gx_search::eval::{Evaluator, Signal, Spec};
use gx_search::sim::SEATS;
use gx_search::sim::leaf::{Leaf, Weights, value_with};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;

use super::roots;

/// A spec over the six signals with the row `w` written out.
fn spec(w: Weights) -> Evaluator {
    let mut s = Spec::DEFAULT;
    let row = [w.life, w.hand, w.permanents, w.stats, w.commander, w.stack];
    s.set_signals(&Signal::ALL).expect("six signals");
    s.set_weights(&row).expect("six weights");
    s.check().expect("one weight per signal");
    s.resolve()
}

/// `(leaf, evaluator)` pairs that must agree.
fn pairs() -> [(Leaf, Evaluator); 3] {
    [
        (Leaf::Played, Evaluator::default()),
        (Leaf::Plain, spec(Weights::PLAIN)),
        (Leaf::Weighted(Weights::COUNTED), spec(Weights::COUNTED)),
    ]
}

/// Compares every pair at `(g, d)` for every searching seat, on copies.
fn check_at(g: &St, d: &Dv, program: &dyn Program, at: &str) {
    for (leaf, ev) in pairs() {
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
fn the_evaluator_is_the_played_leaf() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut seen = 0u32;
    let mut spells = 0u32;
    for r in fx.all() {
        check_at(&r.g, &r.d, fx.program(), &r.label);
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
        if !g.zone_slots(gx_state::zone::stack(SEATS)).is_empty() {
            spells += 1;
        }
        seen += 1;
    }
    assert!(seen > 100, "only {seen} positions were compared");
    assert!(spells > 0, "no position had an object on the stack");
    println!("C21: {seen} positions x {SEATS} seats compared ({spells} with a stack)");
}
