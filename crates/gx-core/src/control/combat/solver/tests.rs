//! Property test: `BlockProblem::max_reward` equals exhaustive enumeration over
//! 10,000 random boards (#81).

use super::*;

mod company;

const SEED: u64 = 0x81_5eed_dead_beef;
const BOARDS: usize = 10_000;
const MAX_BIG_BOARDS: usize = 200;
const MAX_TEST_SIDE: usize = 6;

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn usize(&mut self, n: usize) -> usize {
        (self.next_u64() as usize) % n
    }

    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) != 0
    }
}

fn random_problem(rng: &mut Rng, big_boards: &mut usize) -> BlockProblem {
    let mut prob = BlockProblem::empty();
    let (nb, na) = loop {
        let nb = rng.usize(MAX_TEST_SIDE + 1);
        let na = rng.usize(MAX_TEST_SIDE + 1);
        if nb * na <= 25 {
            break (nb, na);
        }
        if *big_boards < MAX_BIG_BOARDS {
            *big_boards += 1;
            break (nb, na);
        }
    };
    prob.nb = nb;
    prob.na = na;
    for b in 0..nb {
        prob.blk_req[b] = rng.usize(3) as u16;
    }
    for a in 0..na {
        prob.att_rew[a] = rng.usize(3) as u16;
        match rng.usize(5) {
            1 => prob.a_owed_min[a] = 1,
            2 => prob.a_owed_min[a] = 2,
            3 => prob.a_fresh_min[a] = 2,
            4 => prob.a_fresh_min[a] = 3,
            _ => {}
        }
    }
    for b in 0..nb {
        for a in 0..na {
            if rng.bool() {
                prob.set_edge(b, a, rng.bool(), rng.usize(3) as u16);
            }
        }
    }
    random_kinds(rng, &mut prob);
    prob
}

/// Rewards of a second blocker, and attackers that must be blocked by a creature of some kind.
fn random_kinds(rng: &mut Rng, prob: &mut BlockProblem) {
    for a in 0..prob.na {
        prob.att_rew_2[a] = rng.usize(1 + usize::from(prob.att_rew[a])) as u16;
    }
    // Attackers that exactly one creature must block, with so many blockers now.
    for a in 0..prob.na {
        let two = prob.a_fresh_min[a] != 0 || prob.a_owed_min[a] != 0;
        if !two && rng.usize(4) == 0 {
            prob.once.push(a, 1 + rng.usize(2) as u16, rng.usize(3));
        }
    }
    for _ in 0..rng.usize(3) {
        if prob.na > 0 {
            prob.must_be_blocked_by(rng.usize(prob.na), rng.next_u64() & ((1 << prob.nb) - 1));
        }
    }
}

/// Owed lower bound of attacker `a` when `extra_a` is being declared: > 0 only for a half-made
/// minimum-blocker attacker (already owed or fresh min >= 2 with `extra_a == Some(a)`).
fn owed_lb(prob: &BlockProblem, a: usize, extra_a: Option<usize>) -> u8 {
    let owed = prob.a_owed_min[a];
    let fresh = prob.a_fresh_min[a];
    if extra_a == Some(a) {
        if fresh >= 2 {
            fresh - 1
        } else {
            owed.saturating_sub(1)
        }
    } else {
        owed
    }
}

struct OracleState {
    by: [u64; MAX_TEST_SIDE],
    free_by: [u64; MAX_TEST_SIDE],
    taxed: [u8; MAX_TEST_SIDE],
}

/// Every declaration from blocker `b` on, who has made `made` blocks, of attackers before `from`.
fn oracle_dfs(
    prob: &BlockProblem,
    (b, from, made): (usize, usize, u16),
    (skip_mask, allow_taxed_owed): (u64, bool),
    (extra_b, extra_a): (Option<usize>, Option<usize>),
    state: &mut OracleState,
    pair_reward: i32,
    best: &mut Option<i32>,
) {
    if b == prob.nb {
        let mut total = pair_reward;
        for (a, &who) in state.by.iter().enumerate().take(prob.na) {
            let cnt = who.count_ones() as u8;
            total += { prob.by_some.asked(a) }
                .filter(|k| k & state.free_by[a] != 0)
                .count() as i32;
            let (one, two) = (i32::from(prob.att_rew[a]), i32::from(prob.att_rew_2[a]));
            total += prob.once.after(a, extra_a == Some(a), cnt);
            let rem_cap = prob.a_cap[a].saturating_sub(u16::from(extra_a == Some(a)));
            if u16::from(cnt) > rem_cap {
                return;
            }
            let owed = prob.a_owed_min[a];
            let fresh = prob.a_fresh_min[a];
            if extra_a == Some(a) {
                let need = if fresh >= 2 {
                    fresh - 1
                } else {
                    owed.saturating_sub(1)
                };
                if cnt < need {
                    return;
                }
                total += if cnt > 0 { two } else { 0 };
                continue;
            }
            total += [0, one, one + two][usize::from(cnt.min(2))];
            if owed > 0 {
                if cnt < owed {
                    return;
                }
            } else if fresh >= 2 && cnt > 0 && cnt < fresh {
                return;
            }
        }
        *best = Some(best.map_or(total, |cur| cur.max(total)));
        return;
    }

    // Blocker `b` blocks nothing more.
    oracle_dfs(
        prob,
        (b + 1, 0, 0),
        (skip_mask, allow_taxed_owed),
        (extra_b, extra_a),
        state,
        pair_reward,
        best,
    );
    let cap = if extra_b == Some(b) {
        prob.b_cap[b].saturating_sub(1)
    } else {
        prob.b_cap[b]
    };
    if skip_mask & (1u64 << b) != 0 || made == cap {
        return;
    }

    // Blocker `b` blocks one more attacker `a`: free edges always, or taxed edges up to `owed_lb`
    // for a half-made minimum-blocker attacker when `allow_taxed_owed` is set.
    for a in from..prob.na {
        if extra_b == Some(b) && extra_a == Some(a) {
            continue;
        }
        let bit = 1u64 << a;
        let is_free = prob.free[b] & bit != 0;
        let is_taxed_owed = allow_taxed_owed
            && !is_free
            && prob.is_taxed(b, a)
            && state.taxed[a] < owed_lb(prob, a, extra_a);
        if !is_free && !is_taxed_owed {
            continue;
        }
        let own = if made == 0 && extra_b != Some(b) {
            prob.blk_req[b]
        } else {
            0
        };
        let delta = i32::from(own) + i32::from(prob.pair_lure(b, a));
        state.by[a] |= 1 << b;
        if is_free {
            state.free_by[a] |= 1 << b;
        } else {
            state.taxed[a] += 1;
        }
        oracle_dfs(
            prob,
            (b, a + 1, made + 1),
            (skip_mask, allow_taxed_owed),
            (extra_b, extra_a),
            state,
            pair_reward + delta,
            best,
        );
        state.by[a] &= !(1 << b);
        if is_free {
            state.free_by[a] &= !(1 << b);
        } else {
            state.taxed[a] -= 1;
        }
    }
}

fn brute_force_full(
    prob: &BlockProblem,
    skip_mask: u64,
    extra: (Option<usize>, Option<usize>),
    allow_taxed_owed: bool,
) -> Option<i32> {
    if extra.1.is_some_and(|a| prob.a_cap[a] == 0) {
        return None;
    }
    let mut state = OracleState {
        by: [0; MAX_TEST_SIDE],
        free_by: [0; MAX_TEST_SIDE],
        taxed: [0; MAX_TEST_SIDE],
    };
    let mut best = None;
    oracle_dfs(
        prob,
        (0, 0, 0),
        (skip_mask, allow_taxed_owed),
        extra,
        &mut state,
        0,
        &mut best,
    );
    best
}

fn brute_force_masked(prob: &BlockProblem, skip_mask: u64, extra_a: Option<usize>) -> Option<i32> {
    brute_force_full(prob, skip_mask, (None, extra_a), true)
}

fn brute_force(prob: &BlockProblem) -> Option<i32> {
    brute_force_masked(prob, 0, None)
}

#[test]
fn max_reward_matches_exhaustive_enumeration() {
    let mut rng = Rng(SEED);
    let mut nodes = [FlowNode::ZERO; 128];
    let mut arcs = [FlowArc::ZERO; 1024];
    let mut big_boards = 0usize;

    for board_idx in 0..BOARDS {
        let prob = random_problem(&mut rng, &mut big_boards);
        let got = prob.max_reward(&mut nodes, &mut arcs, 0, None);
        let want = brute_force(&prob);
        assert_eq!(
            got,
            want,
            "seed={SEED:#x} board_idx={board_idx} nb={} na={} blk_req={:?} att_rew={:?} owed={:?} fresh={:?} legal={:?} free={:?}",
            prob.nb,
            prob.na,
            &prob.blk_req[..prob.nb],
            &prob.att_rew[..prob.na],
            &prob.a_owed_min[..prob.na],
            &prob.a_fresh_min[..prob.na],
            &prob.legal[..prob.nb],
            &prob.free[..prob.nb],
        );
    }
}

/// Creatures that may block an additional creature: the most, and each block that is part of a best
/// declaration, against every declaration in which nobody blocks one attacker twice (CR 509.1a, 509.1c).
#[test]
fn creatures_that_block_twice_match_exhaustive_enumeration() {
    let mut rng = Rng(SEED);
    let (mut n, mut a) = ([FlowNode::ZERO; 128], [FlowArc::ZERO; 1024]);
    for board in 0..BOARDS {
        let mut prob = random_capped_problem(&mut rng);
        (0..prob.nb).for_each(|b| prob.b_cap[b] = 1 + rng.usize(3) as u16);
        let most = prob.max_reward(&mut n, &mut a, 0, None);
        assert_eq!(most, brute_force(&prob), "seed={SEED:#x} board={board}");
        let Some(most) = most else { continue };
        for (i, j) in (0..prob.nb).flat_map(|i| (0..prob.na).map(move |j| (i, j))) {
            if !prob.is_legal(i, j) {
                continue;
            }
            let (mask, extra_b) = if prob.b_cap[i] > 1 {
                (0, Some(i))
            } else {
                (1u64 << i, None)
            };
            let want = brute_force_full(&prob.obeyed_by(i, j), mask, (extra_b, Some(j)), true)
                .is_some_and(|v| prob.gain(i, j) + v >= most);
            assert_eq!(
                prob.extendable(&mut n, &mut a, most, i, j),
                want,
                "seed={SEED:#x} board={board} pair=({i}, {j})"
            );
        }
    }
}

fn step_problem(prob: &BlockProblem, b: usize, a: usize) -> BlockProblem {
    let mut next = BlockProblem::empty();
    next.na = prob.na;
    for j in 0..prob.na {
        next.a_row[j] = prob.a_row[j];
        next.att_rew[j] = prob.att_rew[j];
        next.att_rew_2[j] = prob.att_rew_2[j];
        next.a_owed_min[j] = prob.a_owed_min[j];
        next.a_fresh_min[j] = prob.a_fresh_min[j];
        next.a_cap[j] = prob.a_cap[j];
    }
    next.once = prob.once.clone();
    next.once.blocked(a);
    (next.att_rew[a], next.att_rew_2[a]) = (prob.att_rew_2[a], 0);
    next.a_cap[a] = prob.a_cap[a].saturating_sub(1);
    if prob.a_fresh_min[a] >= 2 {
        next.a_fresh_min[a] = 0;
        next.a_owed_min[a] = prob.a_fresh_min[a] - 1;
    } else if prob.a_owed_min[a] > 0 {
        next.a_owed_min[a] -= 1;
    }
    for i in 0..prob.nb {
        if i == b {
            continue;
        }
        let dst = next.nb;
        next.b_slot[dst] = prob.b_slot[i];
        next.blk_req[dst] = prob.blk_req[i];
        next.pair_lure[dst] = prob.pair_lure[i];
        next.legal[dst] = prob.legal[i];
        next.free[dst] = prob.free[i];
        next.nb += 1;
    }
    let gone = 1u64 << b;
    for j in 0..prob.na {
        for k in { prob.by_some.asked(j) }.filter(|k| j != a || k & gone == 0) {
            next.must_be_blocked_by(j, k & (gone - 1) | (k >> 1 & !(gone - 1)));
        }
    }
    next
}

#[test]
fn extendable_always_admits_free_witness_step() {
    let mut rng = Rng(SEED);
    let mut nodes = [FlowNode::ZERO; 128];
    let mut arcs = [FlowArc::ZERO; 1024];
    let mut big_boards = 0usize;

    for board_idx in 0..BOARDS {
        let prob = random_problem(&mut rng, &mut big_boards);
        let Some(base_m) = prob.max_reward(&mut nodes, &mut arcs, 0, None) else {
            continue;
        };
        if base_m <= 0 {
            continue;
        }
        for b in 0..prob.nb {
            for a in 0..prob.na {
                if !prob.is_legal(b, a) || !prob.extendable(&mut nodes, &mut arcs, base_m, b, a) {
                    continue;
                }
                let m_next = prob
                    .obeyed_by(b, a)
                    .max_reward(&mut nodes, &mut arcs, 1u64 << b, Some(a))
                    .expect("extendable pair must have a valid remainder");
                let next = step_problem(&prob, b, a);
                assert_eq!(
                    next.max_reward(&mut nodes, &mut arcs, 0, None),
                    Some(m_next),
                    "seed={SEED:#x} board_idx={board_idx} pair=({b}, {a}): post-step max_reward mismatch"
                );
                if next.a_owed_min[a] > 0 {
                    let has_partner = (0..next.nb).any(|b2| {
                        next.is_legal(b2, a)
                            && (m_next == 0
                                || next.extendable(&mut nodes, &mut arcs, m_next, b2, a))
                    });
                    assert!(
                        has_partner,
                        "seed={SEED:#x} board_idx={board_idx} pair=({b}, {a}): owed min-blocker has no extendable partner (m_next={m_next})"
                    );
                } else if m_next > 0 {
                    let has_step = (0..next.nb).any(|b2| {
                        (0..next.na).any(|a2| {
                            (next.free[b2] & (1u64 << a2) != 0
                                || (next.a_owed_min[a2] > 0 && next.is_legal(b2, a2)))
                                && next.extendable(&mut nodes, &mut arcs, m_next, b2, a2)
                        })
                    });
                    assert!(
                        has_step,
                        "seed={SEED:#x} board_idx={board_idx} pair=({b}, {a}): positive remainder m_next={m_next} has no extendable step"
                    );
                }
            }
        }
    }
}

fn random_capped_problem(rng: &mut Rng) -> BlockProblem {
    let mut prob = BlockProblem::empty();
    (prob.nb, prob.na) = (2 + rng.usize(4), 2 + rng.usize(3));
    for b in 0..prob.nb {
        prob.blk_req[b] = rng.usize(3) as u16;
        for a in 0..prob.na {
            if rng.bool() {
                prob.set_edge(b, a, rng.bool(), rng.usize(3) as u16);
            }
        }
    }
    for a in 0..prob.na {
        match rng.usize(6) {
            1 => prob.a_owed_min[a] = 1,
            2 => prob.a_owed_min[a] = 2,
            3 => (prob.a_fresh_min[a], prob.att_rew[a]) = (2, rng.usize(3) as u16),
            4 => (prob.a_fresh_min[a], prob.att_rew[a]) = (3, rng.usize(3) as u16),
            _ => prob.att_rew[a] = rng.usize(3) as u16,
        }
        prob.set_attacker_cap(a, [0, 1, 2, 3, u16::MAX][rng.usize(5)]);
    }
    random_kinds(rng, &mut prob);
    prob
}

#[test]
fn max_blockers_cap_and_skip_mask_unit_cases() {
    let (mut n, mut a) = ([FlowNode::ZERO; 128], [FlowArc::ZERO; 1024]);
    let mk = |nb, cap, lure| {
        let mut p = BlockProblem::empty();
        (p.nb, p.na) = (nb, 1);
        p.set_attacker_cap(0, cap);
        (0..nb).for_each(|b| p.set_edge(b, 0, true, lure));
        p
    };
    let mut p = mk(2, 1, 0);
    (p.att_rew[0], p.a_fresh_min[0]) = (1, 2);
    assert_eq!(p.max_reward(&mut n, &mut a, 0, None), Some(0));
    assert!(!p.extendable_excluding(&mut n, &mut a, 0, 0, 0, 0));
    assert!(p.can_skip_blocker(&mut n, &mut a, 0, 0, 0));

    // MinBlockers(3) + MaxBlockers(2) + MustBeBlocked is unblockable even with 3 blockers.
    let mut r = mk(3, 2, 0);
    (r.att_rew[0], r.a_fresh_min[0]) = (1, 3);
    assert_eq!(r.max_reward(&mut n, &mut a, 0, None), Some(0));
    assert!(!r.extendable_excluding(&mut n, &mut a, 0, 0, 0, 0));
    assert!(r.can_skip_blocker(&mut n, &mut a, 0, 0, 0));

    let mut p = mk(3, 2, 1);
    assert_eq!(p.max_reward(&mut n, &mut a, 0, None), Some(2));
    assert!(p.can_skip_blocker(&mut n, &mut a, 2, 0, 0));
    assert!(!p.can_skip_blocker(&mut n, &mut a, 2, 1, 1));
    assert!(p.extendable_excluding(&mut n, &mut a, 2, 1, 1, 0));
    p.set_attacker_cap(0, 0);
    assert_eq!(p.max_reward(&mut n, &mut a, 0, None), Some(0));
    assert!(!p.extendable_excluding(&mut n, &mut a, 0, 0, 0, 0));

    let mut q = mk(3, u16::MAX, 0);
    q.a_owed_min[0] = 1;
    assert!(q.can_skip_blocker(&mut n, &mut a, 0, 0b01, 1));
    assert!(!q.can_skip_blocker(&mut n, &mut a, 0, 0b11, 2));
    q.a_owed_min[0] = 2;
    assert!(q.can_skip_blocker(&mut n, &mut a, 0, 0, 0));
    assert!(!q.can_skip_blocker(&mut n, &mut a, 0, 0b01, 1));
}

#[test]
fn exhaustive_dfs_equivalence_with_skip_mask_and_caps() {
    let mut rng = Rng(0xc4b2_5e1f_cafe_babe);
    let (mut n, mut a) = ([FlowNode::ZERO; 128], [FlowArc::ZERO; 1024]);
    for board in 0..400 {
        let p = random_capped_problem(&mut rng);
        for mask in 0..(1u64 << p.nb) {
            let got = p.max_reward(&mut n, &mut a, mask, None);
            assert_eq!(got, brute_force_masked(&p, mask, None), "b={board}");
            let Some(m) = got else { continue };
            for b in (0..p.nb).filter(|&b| mask & (1u64 << b) == 0) {
                let nx = mask | (1u64 << b);
                let sk = brute_force_masked(&p, nx, None).is_some_and(|r| r >= m);
                assert_eq!(p.can_skip_blocker(&mut n, &mut a, m, mask, b), sk);
                for j in (0..p.na).filter(|&j| p.is_legal(b, j)) {
                    let ex = brute_force_masked(&p.obeyed_by(b, j), nx, Some(j))
                        .is_some_and(|r| p.gain(b, j) + r >= m);
                    assert_eq!(p.extendable_excluding(&mut n, &mut a, m, mask, b, j), ex);
                }
            }
        }
    }
}

#[test]
fn extra_block_capacity_obeys_two_requirements() {
    let (mut n, mut a) = ([FlowNode::ZERO; 128], [FlowArc::ZERO; 1024]);
    let mut p = BlockProblem::empty();
    p.nb = 1;
    p.na = 2;
    p.att_rew[0] = 1;
    p.att_rew[1] = 1;
    p.blk_req[0] = 1;
    p.set_blocker_cap(0, 2, false);
    p.set_edge(0, 0, true, 0);
    p.set_edge(0, 1, true, 0);
    // Blocking both obeys blk_req once (1) + both attackers (2) = 3.
    assert_eq!(p.max_reward(&mut n, &mut a, 0, None), Some(3));
    assert!(p.extendable(&mut n, &mut a, 3, 0, 0));
    assert!(p.extendable(&mut n, &mut a, 3, 0, 1));
    // After blocking attacker 0, blocker still has capacity 1 (blk_req already met).
    p.att_rew[0] = 0;
    p.set_blocker_cap(0, 1, true);
    p.legal[0] = 1 << 1;
    p.free[0] = 1 << 1;
    assert_eq!(p.max_reward(&mut n, &mut a, 0, None), Some(1));
    assert!(p.extendable(&mut n, &mut a, 1, 0, 1));
    assert!(!p.can_skip_blocker(&mut n, &mut a, 1, 0, 0));
}

/// Taxed attackers with minimum two blockers alongside "exactly one" requirements (CR 509.1c-d):
/// a requirement never forces paying, and a half-made block of a taxed min-2 attacker can still
/// be completed, matching exhaustive enumeration.
#[test]
fn taxed_min_two_with_exactly_one_matches_exhaustive_enumeration() {
    let mut rng = Rng(0x692f_dca7_5091_cdef);
    let (mut n, mut a) = ([FlowNode::ZERO; 128], [FlowArc::ZERO; 1024]);
    for board in 0..2_000 {
        let mut prob = BlockProblem::empty();
        (prob.nb, prob.na) = (2 + rng.usize(4), 2 + rng.usize(3));
        // Attacker 0: "exactly one"; Attacker 1: minimum 2 or 3 (fresh or owed).
        prob.once.push(0, 1 + rng.usize(2) as u16, rng.usize(3));
        match rng.usize(4) {
            0 => prob.a_fresh_min[1] = 2,
            1 => prob.a_fresh_min[1] = 3,
            2 => prob.a_owed_min[1] = 1,
            _ => prob.a_owed_min[1] = 2,
        }
        for j in 2..prob.na {
            prob.att_rew[j] = rng.usize(2) as u16;
            if rng.bool() {
                prob.a_fresh_min[j] = 2;
            }
        }
        let all_taxed = rng.bool();
        for b in 0..prob.nb {
            prob.blk_req[b] = rng.usize(2) as u16;
            for j in 0..prob.na {
                if rng.usize(4) != 0 {
                    let is_free = !all_taxed && j != 1 && rng.bool();
                    prob.set_edge(b, j, is_free, rng.usize(2) as u16);
                }
            }
        }
        let got_free = prob.max_reward_free(&mut n, &mut a, 0, None);
        assert_eq!(
            got_free,
            brute_force_full(&prob, 0, (None, None), false),
            "board={board} max_reward_free"
        );
        let got = prob.max_reward(&mut n, &mut a, 0, None);
        assert_eq!(got, brute_force(&prob), "board={board} max_reward");
        let base_m = got_free.or(got).unwrap_or(0);
        for b in 0..prob.nb {
            for j in 0..prob.na {
                if !prob.is_legal(b, j) {
                    continue;
                }
                let want = brute_force_masked(&prob.obeyed_by(b, j), 1u64 << b, Some(j))
                    .is_some_and(|r| prob.gain(b, j) + r >= base_m);
                assert_eq!(
                    prob.extendable(&mut n, &mut a, base_m, b, j),
                    want,
                    "board={board} pair=({b}, {j}) base_m={base_m}"
                );
            }
        }
    }
}
