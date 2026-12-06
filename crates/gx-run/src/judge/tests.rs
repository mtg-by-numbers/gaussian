//! The judge's pure parts: the candidate rule, the placing of proposals, the
//! search arm grammar, and the three regrets (raw, cross-fitted, relative).

use gx_search::sim::Settle;

use super::*;

/// A judgement from rows of `(world, shares)`.
fn judged(rows: &[(u32, &[Option<f64>])]) -> Judged {
    Judged {
        n: rows.first().map_or(0, |r| r.1.len()),
        worlds: rows.iter().map(|&(r, v)| (r, v.to_vec())).collect(),
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-12
}

#[test]
fn candidates_are_the_base_answer_then_ascending_codes_without_mana() {
    let mana = u32::from(class::MANA) << 24;
    let cast = u32::from(class::CAST) << 24;
    assert_eq!(class_of(mana), class::MANA, "the class is the top byte");
    // Index 3 is the base answer; index 1 is a mana ability.
    let codes = [cast | 9, mana | 1, cast | 2, 0, cast | 5];
    assert_eq!(candidates(&codes, 3), vec![3, 2, 4, 0]);
    // Six at most, the base first.
    let many: Vec<u32> = (0..10).map(|i| cast | (20 - i)).collect();
    assert_eq!(candidates(&many, 0), vec![0, 9, 8, 7, 6, 5]);
}

#[test]
fn a_proposal_outside_the_candidates_is_an_extra_edge_once() {
    let cands = [4u16, 0, 2];
    let (at, extra) = place(&cands, &[2, 7, 4, 7, 9]);
    assert_eq!(at, vec![2, 3, 0, 3, 4]);
    assert_eq!(extra, vec![7, 9]);
    assert_eq!(place(&cands, &[]), (vec![], vec![]));
}

#[test]
fn a_search_judge_is_read_by_pairs_grammar() {
    let s = Search::of("search-tree-25").unwrap();
    assert_eq!((s.kind, s.walk), (Kind::Tree, Walk::Hbot));
    assert_eq!(s.cfg.sims, 25);
    assert_eq!(s.cfg.leaf_settle, Settle::Stack);
    let s = Search::of("search-tree-100-heuristic").unwrap();
    assert_eq!(
        (s.kind, s.walk, s.cfg.sims),
        (Kind::Tree, Walk::Heuristic, 100)
    );
    assert_eq!(Search::of("search-flat").unwrap().kind, Kind::Flat);
    for bad in ["", "hbot", "played", "search-tree-25-bogus", "search-"] {
        assert!(Search::of(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_truth_is_the_mean_over_the_worlds_its_playout_finished() {
    let j = judged(&[
        (0, &[Some(0.5), Some(0.0)]),
        (2, &[Some(1.0), None]),
        (3, &[Some(0.0), None]),
    ]);
    assert_eq!(j.truth(), vec![Some(0.5), Some(0.0)]);
    // The even worlds, then the odd: the second has none for candidate 1.
    assert_eq!(j.means(|r| r % 2 == 0), vec![Some(0.75), Some(0.0)]);
    assert_eq!(j.means(|r| r % 2 == 1), vec![Some(0.0), None]);
    assert_eq!(Judged::default().truth(), Vec::<Option<f64>>::new());
}

#[test]
fn cross_fitting_removes_the_winners_curse_of_pure_noise() {
    // Two candidates alike in truth, each lucky on one half: the raw regret
    // of either pick reads the noise's maximum, and the cross-fitted one is
    // below zero: each half's best was only lucky on that half.
    let j = judged(&[
        (0, &[Some(1.0), Some(0.0)]),
        (1, &[Some(0.0), Some(1.0)]),
        (2, &[Some(1.0), Some(0.0)]),
        (3, &[Some(0.0), Some(1.0)]),
    ]);
    let r = j.regret(0, None).unwrap();
    assert!(near(r.raw, 0.0), "equal means: {r:?}");
    // Chosen on the even worlds (candidate 0), scored on the odd: 0 - 0 = 0;
    // chosen on the odd (candidate 1), scored on the even: 0 - 1 = -1.
    assert!(near(r.cross.unwrap(), -0.5), "{r:?}");
    let r = j.regret(1, None).unwrap();
    assert!(near(r.cross.unwrap(), -0.5), "{r:?}");
}

#[test]
fn a_real_gap_survives_cross_fitting() {
    let j = judged(&[
        (0, &[Some(1.0), Some(0.0), Some(0.5)]),
        (1, &[Some(1.0), Some(0.25), Some(0.5)]),
    ]);
    let r = j.regret(1, Some(2)).unwrap();
    assert!(near(r.raw, 0.875), "{r:?}");
    // Even: best 0, scored on odd 1.0 - 0.25; odd: best 0, scored on even 1.0 - 0.0.
    assert!(near(r.cross.unwrap(), 0.875), "{r:?}");
    // The reference (candidate 2) less the pick: no maximum in it.
    assert!(near(r.relative.unwrap(), 0.5 - 0.125), "{r:?}");
    let best = j.regret(0, Some(0)).unwrap();
    assert_eq!(
        (best.raw, best.cross, best.relative),
        (0.0, Some(0.0), Some(0.0))
    );
}

#[test]
fn a_regret_needs_the_picks_truth_and_a_half_needs_both() {
    let j = judged(&[(0, &[Some(1.0), None]), (2, &[Some(0.5), None])]);
    assert_eq!(j.regret(1, None), None, "no playout of the pick finished");
    assert_eq!(j.regret(5, None), None, "not a candidate");
    // Every world even: the odd half is empty, so no cross-fit.
    let r = j.regret(0, Some(1)).unwrap();
    assert_eq!((r.raw, r.cross, r.relative), (0.0, None, None));
}
