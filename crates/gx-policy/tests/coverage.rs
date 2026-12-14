//! `coverage`: the share of decisions that leave `fixed-commander`'s answer,
//! where it goes, and that the draw is a function of the decision alone.

gx_alloc::install!();

use gx_policy::coverage::{SHARE, depart, pick, precombat};
use gx_policy::seed::tag;
use gx_policy::{Ctx, draw};

fn cx(seed: u64, ordinal: u32) -> Ctx {
    Ctx {
        seed,
        seat: 1,
        ordinal,
        turn: 0,
    }
}

#[test]
fn one_decision_in_share_leaves_the_default_for_another_code() {
    for n in [2usize, 3, 5] {
        for default in [0u16, 1] {
            let (mut left, mut hits) = (0u32, vec![0u32; n]);
            let total = 6000u32;
            for o in 0..total {
                let a = depart(&cx(9, o), n, default);
                assert!(usize::from(a) < n, "answer {a} outside {n} codes");
                if a != default {
                    left += 1;
                    hits[usize::from(a)] += 1;
                }
            }
            let want = f64::from(total) / f64::from(SHARE);
            assert!(
                (f64::from(left) - want).abs() < want * 0.1,
                "n={n} default={default}: left {left} of {total}"
            );
            assert_eq!(hits[usize::from(default)], 0);
            let each = f64::from(left) / (n as f64 - 1.0);
            for (i, &h) in hits.iter().enumerate().filter(|&(i, _)| i != usize::from(default)) {
                assert!(
                    (f64::from(h) - each).abs() < each * 0.2,
                    "n={n} code {i}: {h} of {left}"
                );
            }
        }
    }
}

#[test]
fn a_single_code_has_no_other_answer() {
    for o in 0..200 {
        assert_eq!(depart(&cx(3, o), 1, 0), 0);
        assert_eq!(depart(&cx(3, o), 0, 0), 0);
    }
}

#[test]
fn the_answer_is_a_function_of_the_decision() {
    for o in 0..200 {
        assert_eq!(depart(&cx(4, o), 4, 2), depart(&cx(4, o), 4, 2));
        let k = draw(&cx(4, o), tag::COVERAGE, SHARE * 3);
        let a = depart(&cx(4, o), 4, 2);
        assert_eq!(a == 2, k >= 3);
    }
}

#[test]
fn a_precombat_activation_is_taken_one_time_in_share() {
    for n in [1usize, 2, 4] {
        let (mut took, mut hits) = (0u32, vec![0u32; n]);
        let total = 6000u32;
        for o in 0..total {
            if let Some(k) = precombat(&cx(5, o), n) {
                assert!(k < n, "activation {k} outside {n}");
                took += 1;
                hits[k] += 1;
            }
        }
        let want = f64::from(total) / f64::from(SHARE);
        assert!((f64::from(took) - want).abs() < want * 0.1, "n={n}: took {took}");
        let each = f64::from(took) / n as f64;
        for (k, &h) in hits.iter().enumerate() {
            assert!((f64::from(h) - each).abs() < each * 0.2, "n={n} activation {k}: {h}");
        }
    }
    assert_eq!(precombat(&cx(5, 0), 0), None);
}

#[test]
fn a_pick_reaches_every_candidate() {
    for n in [2usize, 3, 6] {
        let mut hits = vec![0u32; n];
        for o in 0..3000 {
            let k = pick(&cx(6, o), n);
            assert!(k < n);
            hits[k] += 1;
        }
        let each = 3000.0 / n as f64;
        for (k, &h) in hits.iter().enumerate() {
            assert!((f64::from(h) - each).abs() < each * 0.2, "n={n} candidate {k}: {h}");
        }
    }
}
