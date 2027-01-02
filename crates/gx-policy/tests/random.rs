//! `Random`'s answer is a function of `(seed, seat, ordinal)` and the list's
//! length only (nothing is remembered), and the registry finds the baselines.

gx_alloc::install!();

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::{Board, Pending, SeatView};
use gx_policy::seed::tag;
use gx_policy::{Baseline, Ctx, Policy, Random, answer, baseline, draw, info, names};
use gx_state::store::n4;

fn decision(count: u16) -> Decision {
    Decision {
        seat: 1,
        answerer: 1,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count,
        tag: 1,
    }
}

fn codes(n: usize) -> Vec<u32> {
    (0..n as u32).map(|i| code(class::CHOOSE, i)).collect()
}

fn cx(seed: u64, seat: u8, ordinal: u32, turn: u32) -> Ctx {
    Ctx {
        seed,
        seat,
        ordinal,
        turn,
    }
}

fn ask(p: &mut impl Policy, g: &mut n4::Store, n: usize, c: &Ctx) -> u16 {
    answer(p, g, None, &decision(n as u16), &codes(n), c)
}

#[test]
fn random_answers_depend_on_seed_seat_and_ordinal_only() {
    let mut g = Box::new(n4::Store::EMPTY);
    let mut fresh = Random;
    // A policy with a long, different history of other decisions.
    let mut used = Random;
    for k in 0..200u32 {
        ask(
            &mut used,
            &mut g,
            3 + (k % 11) as usize,
            &cx(u64::from(k), (k % 4) as u8, k, k * 3),
        );
    }
    used.reset(5, 0);
    for ordinal in 0..64u32 {
        let c = cx(9, 2, ordinal, 1);
        let a = ask(&mut fresh, &mut g, 10, &c);
        assert_eq!(
            a,
            ask(&mut used, &mut g, 10, &c),
            "ordinal {ordinal}: history"
        );
        assert_eq!(
            a,
            ask(&mut fresh, &mut g, 10, &cx(9, 2, ordinal, 77)),
            "the turn is not an input"
        );
        assert_eq!(u32::from(a), draw(&c, tag::RANDOM, 10), "it is the draw");
        assert!(a < 10);
    }
    // And it does vary with each of the three.
    let answers = |f: &dyn Fn(u32) -> Ctx| -> usize {
        let mut g = Box::new(n4::Store::EMPTY);
        let mut seen = [false; 10];
        for i in 0..64 {
            seen[usize::from(ask(&mut Random, &mut g, 10, &f(i)))] = true;
        }
        seen.iter().filter(|&&s| s).count()
    };
    assert!(answers(&|i| cx(1, 0, i, 0)) >= 8, "over ordinals");
    assert!(answers(&|i| cx(u64::from(i), 0, 3, 0)) >= 8, "over seeds");
    assert!(answers(&|i| cx(1, (i % 4) as u8, 3, 0)) >= 2, "over seats");
    // A one-entry list has one answer; an empty one answers 0.
    assert_eq!(ask(&mut Random, &mut g, 1, &cx(1, 0, 0, 0)), 0);
    assert_eq!(ask(&mut Random, &mut g, 0, &cx(1, 0, 0, 0)), 0);
}

#[test]
fn the_view_is_the_answerers_and_the_answer_is_clamped() {
    struct Wild;
    impl Policy for Wild {
        fn info(&self) -> &'static gx_policy::Info {
            gx_policy::info("first").expect("registered")
        }
        fn reset(&mut self, _: u64, _: u8) {}
        fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, _: &Ctx) -> u16 {
            assert_eq!(v.seat(), p.answerer, "the view is the answering seat's");
            u16::MAX
        }
    }
    let mut g = Box::new(n4::Store::EMPTY);
    assert_eq!(
        ask(&mut Wild, &mut g, 5, &cx(1, 1, 0, 0)),
        4,
        "clamped below the list"
    );
    assert_eq!(ask(&mut Wild, &mut g, 0, &cx(1, 1, 0, 0)), 0, "no list, 0");
    // The seat view refuses another seat's decision.
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let d = decision(3);
    let c = codes(3);
    assert!(
        v.options(&Pending::of(&d, &c)).is_err(),
        "seat 0 may not read seat 1's decision"
    );
}

#[test]
fn the_registry_names_every_baseline() {
    assert_eq!(
        names(),
        [
            "first",
            "random",
            "fixed",
            "fixed-commander",
            "heuristic",
            "hbot",
            "hbot-v1",
            "hbot-v3",
            "coverage"
        ]
    );
    for name in names() {
        let b = baseline(name).expect("registered");
        let i = info(name).expect("registered");
        assert_eq!(b.info().name, *name);
        assert!(std::ptr::eq(b.info(), i), "one Info per policy");
        let tier = if name.starts_with("hbot") {
            gx_policy::Tier::Experimental
        } else {
            gx_policy::Tier::Baseline
        };
        assert_eq!(i.tier, tier);
        assert_eq!(
            i.memory_bytes == 0,
            !name.starts_with("fixed") && *name != "heuristic" && *name != "coverage" && !name.starts_with("hbot")
        );
    }
    assert!(baseline("nope").is_none() && info("nope").is_none());
    // Object safe, and forkable by a driver that asks for `Clone`.
    fn fork<P: Policy + Clone>(p: &P) -> P {
        p.clone()
    }
    let b: Baseline = baseline("random").expect("registered");
    let mut boxed: Box<dyn Policy> = Box::new(fork(&b));
    boxed.reset(1, 0);
    assert_eq!(boxed.info().name, "random");
}
