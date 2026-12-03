//! Property test: `BlockProblem::max_reward` equals exhaustive enumeration over
//! 10,000 random boards (#81).

use super::*;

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
        prob.lure_rew[a] = rng.usize(3) as u16;
        match rng.usize(3) {
            1 => prob.a_owed_menace[a] = true,
            2 => prob.a_fresh_menace[a] = true,
            _ => {}
        }
    }
    for b in 0..nb {
        for a in 0..na {
            if rng.bool() {
                prob.set_edge(b, a, rng.bool());
            }
        }
    }
    prob
}

fn oracle_dfs(
    prob: &BlockProblem,
    b: usize,
    counts: &mut [u8; MAX_TEST_SIDE],
    pair_reward: i32,
    best: &mut Option<i32>,
) {
    if b == prob.nb {
        let mut total = pair_reward;
        for (a, &cnt) in counts.iter().enumerate().take(prob.na) {
            if prob.a_owed_menace[a] {
                // Already had 1 declared blocker: 0 remaining leaves 1 total (illegal).
                if cnt == 0 {
                    return;
                }
            } else {
                if prob.a_fresh_menace[a] && cnt == 1 {
                    return;
                }
                if cnt > 0 {
                    total += i32::from(prob.att_rew[a]);
                }
            }
        }
        *best = Some(best.map_or(total, |cur| cur.max(total)));
        return;
    }

    // Blocker `b` blocks nothing.
    oracle_dfs(prob, b + 1, counts, pair_reward, best);

    // Blocker `b` blocks one attacker `a` (tax-free completions only).
    for a in 0..prob.na {
        let bit = 1u64 << a;
        if prob.free[b] & bit == 0 {
            continue;
        }
        let delta = i32::from(prob.blk_req[b]) + i32::from(prob.lure_rew[a]);
        counts[a] += 1;
        oracle_dfs(prob, b + 1, counts, pair_reward + delta, best);
        counts[a] -= 1;
    }
}

fn brute_force(prob: &BlockProblem) -> Option<i32> {
    let mut counts = [0u8; MAX_TEST_SIDE];
    let mut best = None;
    oracle_dfs(prob, 0, &mut counts, 0, &mut best);
    best
}

#[test]
fn max_reward_matches_exhaustive_enumeration() {
    let mut rng = Rng(SEED);
    let mut nodes = [FlowNode::ZERO; 128];
    let mut arcs = [FlowArc::ZERO; 1024];
    let mut big_boards = 0usize;

    for board_idx in 0..BOARDS {
        let prob = random_problem(&mut rng, &mut big_boards);
        let got = prob.max_reward(&mut nodes, &mut arcs, None, None);
        let want = brute_force(&prob);
        assert_eq!(
            got,
            want,
            "seed={SEED:#x} board_idx={board_idx} nb={} na={} blk_req={:?} att_rew={:?} lure_rew={:?} owed={:?} fresh={:?} legal={:?} free={:?}",
            prob.nb,
            prob.na,
            &prob.blk_req[..prob.nb],
            &prob.att_rew[..prob.na],
            &prob.lure_rew[..prob.na],
            &prob.a_owed_menace[..prob.na],
            &prob.a_fresh_menace[..prob.na],
            &prob.legal[..prob.nb],
            &prob.free[..prob.nb],
        );
    }
}

fn step_problem(prob: &BlockProblem, b: usize, a: usize) -> BlockProblem {
    let mut next = BlockProblem::empty();
    next.na = prob.na;
    for j in 0..prob.na {
        next.a_row[j] = prob.a_row[j];
        next.att_rew[j] = prob.att_rew[j];
        next.lure_rew[j] = prob.lure_rew[j];
        next.a_owed_menace[j] = prob.a_owed_menace[j];
        next.a_fresh_menace[j] = prob.a_fresh_menace[j];
    }
    next.att_rew[a] = 0;
    if prob.a_fresh_menace[a] {
        next.a_fresh_menace[a] = false;
        next.a_owed_menace[a] = true;
    } else if prob.a_owed_menace[a] {
        next.a_owed_menace[a] = false;
    }
    for i in 0..prob.nb {
        if i == b {
            continue;
        }
        let dst = next.nb;
        next.b_slot[dst] = prob.b_slot[i];
        next.blk_req[dst] = prob.blk_req[i];
        next.legal[dst] = prob.legal[i];
        next.free[dst] = prob.free[i];
        next.nb += 1;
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
        let Some(base_m) = prob.max_reward(&mut nodes, &mut arcs, None, None) else {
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
                    .max_reward(&mut nodes, &mut arcs, Some(b), Some(a))
                    .expect("extendable pair must have a valid remainder");
                let next = step_problem(&prob, b, a);
                assert_eq!(
                    next.max_reward(&mut nodes, &mut arcs, None, None),
                    Some(m_next),
                    "seed={SEED:#x} board_idx={board_idx} pair=({b}, {a}): post-step max_reward mismatch"
                );
                if next.a_owed_menace[a] {
                    let bit = 1u64 << a;
                    let has_free_partner = (0..next.nb).any(|b2| {
                        next.free[b2] & bit != 0
                            && (m_next == 0
                                || next.extendable(&mut nodes, &mut arcs, m_next, b2, a))
                    });
                    assert!(
                        has_free_partner,
                        "seed={SEED:#x} board_idx={board_idx} pair=({b}, {a}): owed menace has no free extendable partner (m_next={m_next})"
                    );
                } else if m_next > 0 {
                    let has_free_step = (0..next.nb).any(|b2| {
                        (0..next.na).any(|a2| {
                            next.free[b2] & (1u64 << a2) != 0
                                && next.extendable(&mut nodes, &mut arcs, m_next, b2, a2)
                        })
                    });
                    assert!(
                        has_free_step,
                        "seed={SEED:#x} board_idx={board_idx} pair=({b}, {a}): positive remainder m_next={m_next} has no free extendable step"
                    );
                }
            }
        }
    }
}
