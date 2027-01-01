//! `BlockProblem::together` equals exhaustive enumeration: every way the blockers can block, judged as
//! one set (CR 509.1b, 509.1c).

use super::*;
use crate::control::combat::checks::company::{Company, NOBODY};
use crate::control::combat::{SlotSet, set_slot};

/// The slot of a creature that blocks already.
const DECLARED: u16 = 40;

fn random_company(rng: &mut Rng, nb: usize) -> Company {
    let mut co = Company::NONE;
    for b in 0..nb as u16 {
        match rng.usize(8) {
            0 => set_slot(&mut co.one, b),
            1 => set_slot(&mut co.two, b),
            2..=4 => {
                let mut of = NOBODY;
                (0..nb as u16)
                    .filter(|_| rng.usize(3) > 0)
                    .for_each(|s| set_slot(&mut of, s));
                if rng.bool() {
                    set_slot(&mut of, DECLARED);
                }
                assert!(co.need(b, 1 + rng.usize(2) as u8, of));
            }
            _ => {}
        }
    }
    if rng.usize(4) == 0 {
        let mut all = NOBODY;
        (0..nb as u16).for_each(|s| set_slot(&mut all, s));
        assert!(co.need(DECLARED, 1, all));
    }
    co
}

/// The best of every completion from blocker `b` on.
fn every(
    p: &BlockProblem,
    co: &Company,
    b: usize,
    (skip, extra_a): (u64, Option<usize>),
    (set, reward): (SlotSet, i32),
    by: &mut [u64; MAX_TEST_SIDE],
    best: &mut Option<i32>,
) {
    if b == p.nb {
        let mut total = None;
        judge(p, extra_a, by, reward, &mut total);
        if let Some(v) = total.filter(|_| co.legal(&set)) {
            *best = Some(best.map_or(v, |x| x.max(v)));
        }
        return;
    }
    every(p, co, b + 1, (skip, extra_a), (set, reward), by, best);
    if skip & (1 << b) != 0 {
        return;
    }
    let mut more = set;
    set_slot(&mut more, b as u16);
    for a in (0..p.na).filter(|&a| p.free[b] & (1 << a) != 0) {
        let gain = i32::from(p.blk_req[b]) + i32::from(p.pair_lure(b, a));
        by[a] |= 1 << b;
        every(
            p,
            co,
            b + 1,
            (skip, extra_a),
            (more, reward + gain),
            by,
            best,
        );
        by[a] &= !(1 << b);
    }
}

/// The value of one whole declaration by the older oracle, which looks at the attackers only.
fn judge(
    p: &BlockProblem,
    extra_a: Option<usize>,
    by: &mut [u64; MAX_TEST_SIDE],
    reward: i32,
    out: &mut Option<i32>,
) {
    if extra_a.is_some_and(|a| p.a_cap[a] == 0) {
        return;
    }
    let mut state = OracleState {
        by: *by,
        free_by: *by,
        taxed: [0u8; MAX_TEST_SIDE],
    };
    oracle_dfs(
        p,
        (p.nb, 0, 0),
        (0, false),
        (None, extra_a),
        &mut state,
        reward,
        out,
    );
}

#[test]
fn the_best_completion_with_company_matches_every_declaration() {
    let mut rng = Rng(0x5eed_c0de_1234_5678);
    let (mut n, mut a) = ([FlowNode::ZERO; 128], [FlowArc::ZERO; 1024]);
    let (mut split, mut none) = (0, 0);
    for board in 0..6000 {
        let mut p = random_capped_problem(&mut rng);
        (0..p.nb).for_each(|b| p.b_slot[b] = b as u16);
        let co = random_company(&mut rng, p.nb);
        let mut declared = NOBODY;
        if rng.bool() {
            set_slot(&mut declared, DECLARED);
        }
        let plain = p.max_reward(&mut n, &mut a, 0, None);
        p.set_company(co, declared);
        let mut by = [0; MAX_TEST_SIDE];
        let mut want = None;
        every(&p, &co, 0, (0, None), (declared, 0), &mut by, &mut want);
        let got = p.max_reward(&mut n, &mut a, 0, None);
        assert_eq!(got, want, "board {board}");
        split += u32::from(got != plain);
        none += u32::from(got.is_none());
        let Some(m) = got else { continue };
        for b in 0..p.nb {
            let mut me = declared;
            set_slot(&mut me, b as u16);
            for j in (0..p.na).filter(|&j| p.is_legal(b, j)) {
                let mut rest = None;
                every(
                    &p.obeyed_by(b, j),
                    &co,
                    0,
                    (1 << b, Some(j)),
                    (me, 0),
                    &mut by,
                    &mut rest,
                );
                let ex = rest.is_some_and(|r| p.gain(b, j) + r >= m);
                assert_eq!(
                    p.extendable(&mut n, &mut a, m, b, j),
                    ex,
                    "board {board} {b} {j}"
                );
            }
        }
    }
    assert!(split > 500 && none > 50, "{split} {none}");
}

#[test]
fn a_creature_that_may_block_twice_is_one_creature() {
    let (mut n, mut a) = ([FlowNode::ZERO; 128], [FlowArc::ZERO; 1024]);
    let mut p = BlockProblem::empty();
    (p.nb, p.na) = (2, 2);
    p.b_slot[1] = 1;
    p.set_blocker_cap(0, 2, false);
    p.set_edge(0, 0, true, 0);
    p.set_edge(0, 1, true, 0);
    let mut co = Company::NONE;
    let mut both = NOBODY;
    set_slot(&mut both, 0);
    set_slot(&mut both, 1);
    assert!(co.need(0, 1, both));
    p.set_company(co, NOBODY);
    assert!(!p.extendable(&mut n, &mut a, 0, 0, 0));
    p.set_edge(1, 1, true, 0);
    assert!(p.extendable(&mut n, &mut a, 0, 0, 0));
}
