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

    // Blocker `b` blocks one attacker `a`.
    for a in 0..prob.na {
        let bit = 1u64 << a;
        let is_free = prob.free[b] & bit != 0;
        let is_legal = prob.legal[b] & bit != 0;
        let delta = if is_free {
            i32::from(prob.blk_req[b]) + i32::from(prob.lure_rew[a])
        } else if prob.a_owed_menace[a] && is_legal {
            0
        } else {
            continue;
        };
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
