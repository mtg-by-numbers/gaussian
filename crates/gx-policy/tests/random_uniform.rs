//! `Random` is uniform over the whole legal list, independent across
//! decisions, and blind to the board (proposal section 4, "Uniform-random
//! policy spec"; [`gx_policy::random`] states it, `docs/seeding.md` seeds a
//! series of games).
//!
//! Every seed here is fixed, so the draw is deterministic: the test either
//! always passes or always fails, and a failure names the statistic and its
//! bound rather than a "sometimes".

gx_alloc::install!();

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::{class, code};
use gx_policy::seed::splitmix64;
use gx_policy::{Ctx, Random, answer};
use gx_state::store::n4;

/// Answers per distribution check: 20,000, so the smallest bin of `n = 61`
/// expects 327.9 answers and the largest tail is still a real sample.
const SAMPLES: usize = 20_000;

/// The `n` values the brief names: a coin, a small odd list, a combat
/// choice, and the two widest lists a walk poses.
const WIDTHS: [usize; 5] = [2, 3, 7, 16, 61];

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

/// The `i`th of [`SAMPLES`] decisions: game seed `splitmix64(0x5eed ^ i)`
/// (never `i`, which would collide across games, see `docs/seeding.md`),
/// seats 0 to 3 in rotation, ordinals 0 up, and a turn that must not matter.
fn sample(i: usize) -> Ctx {
    Ctx {
        seed: splitmix64(0x5eed ^ i as u64),
        seat: (i % 4) as u8,
        ordinal: (i / 4) as u32,
        turn: (i % 13) as u32,
    }
}

/// The 0.999 quantile of the chi-square distribution with `df` degrees of
/// freedom, that is the `q` with `P(X > q) = 0.001`.
///
/// How they were computed: the regularized upper incomplete gamma
/// `Q(df/2, q/2)` was evaluated with the Numerical Recipes series and
/// continued fraction (`gser`/`gcf`) and inverted by bisection, which
/// reproduces the published 0.05 quantiles 3.841459 (`df = 1`), 5.991465
/// (`df = 2`), 12.591587 (`df = 6`), 24.995790 (`df = 15`) and 79.081944
/// (`df = 60`). The values below are that inversion at `P = 0.001`, which a
/// fixed seed set meets unless the draw is biased.
fn chi2_999(df: u32) -> f64 {
    match df {
        1 => 10.827_566_2,
        2 => 13.815_510_6,
        6 => 22.457_744_5,
        15 => 37.697_298_2,
        // A lag-1 pair table over 7 answers has 7 x 7 - 1 = 48 degrees.
        48 => 84.037_133_7,
        60 => 99.607_233_1,
        _ => panic!("no tabulated 0.999 quantile for {df} degrees of freedom"),
    }
}

/// Pearson's statistic of `obs` against equal expected counts.
fn chi2(obs: &[u32]) -> f64 {
    let total: u32 = obs.iter().sum();
    let expected = f64::from(total) / obs.len() as f64;
    obs.iter()
        .map(|&o| {
            let d = f64::from(o) - expected;
            d * d / expected
        })
        .sum()
}

fn chi2_over(g: &mut n4::Store, n: usize) -> f64 {
    let mut counts = vec![0u32; n];
    let list = codes(n);
    let d = decision(n as u16);
    let mut pol = Random;
    for i in 0..SAMPLES {
        let a = answer(&mut pol, &mut *g, None, &d, &list, &sample(i));
        counts[usize::from(a)] += 1;
    }
    chi2(&counts)
}

/// Each answer is uniform over `0..n`: the five histograms sit under the
/// 0.999 quantile for `n - 1` degrees of freedom, so a bias of even a few
/// parts in a thousand would fail the test.
#[test]
fn the_answer_is_uniform_over_the_whole_list() {
    let mut g = Box::new(n4::Store::EMPTY);
    for n in WIDTHS {
        let stat = chi2_over(&mut g, n);
        let bound = chi2_999(n as u32 - 1);
        println!("uniform n={n}: chi2 {stat:.3} (df {}) < {bound:.4}", n - 1);
        assert!(
            stat < bound,
            "n = {n}: chi-square {stat:.3} is not below the 0.999 quantile {bound:.4}"
        );
    }
}

/// A decision's answer carries no information about the seat's next one:
/// the lag-1 pair table over `n = 7` passes the same chi-square on
/// `7 x 7 - 1 = 48` degrees of freedom, so consecutive picks are not
/// correlated (there is no generator state to walk).
#[test]
fn consecutive_answers_are_independent() {
    let n = 7;
    let mut g = Box::new(n4::Store::EMPTY);
    let list = codes(n);
    let d = decision(n as u16);
    let mut pol = Random;
    let mut pairs = vec![0u32; n * n];
    // One pair per sample: the answer at ordinal `k` and at `k + 1` for the
    // same game seed and seat.
    for i in 0..SAMPLES {
        let cx = sample(i);
        let next = Ctx {
            ordinal: cx.ordinal + 1,
            ..cx
        };
        let a = usize::from(answer(&mut pol, &mut *g, None, &d, &list, &cx));
        let b = usize::from(answer(&mut pol, &mut *g, None, &d, &list, &next));
        pairs[a * n + b] += 1;
    }
    let stat = chi2(&pairs);
    let bound = chi2_999(48);
    println!("lag-1 n=7: chi2 {stat:.3} (df 48) < {bound:.4}");
    assert!(
        stat < bound,
        "lag-1 chi-square {stat:.3} is not below the 0.999 quantile {bound:.4}"
    );
}

/// The answer is the draw, so the board cannot move it: two stores whose
/// seat records, whole-game facts, commander damage and turn differ answer
/// the same `(seed, seat, ordinal, n)` identically. `Random` reads no view.
#[test]
fn the_board_does_not_change_the_answer() {
    let mut cold = Box::new(n4::Store::EMPTY);
    let mut hot = Box::new(n4::Store::EMPTY);
    hot.seats[0].life = 1;
    hot.seats[1].poison = 9;
    hot.seats[2].life = 400;
    hot.seat_facts[3].turns_taken = 12;
    hot.cmd_damage[0][1] = 21;
    hot.turn_plan.turn_no = 9;
    assert_ne!(
        hot.seats[0].life, cold.seats[0].life,
        "the two boards differ"
    );

    let mut pol = Random;
    for n in WIDTHS {
        let list = codes(n);
        let d = decision(n as u16);
        for i in 0..512 {
            let cx = sample(i);
            assert_eq!(
                answer(&mut pol, &mut *hot, None, &d, &list, &cx),
                answer(&mut pol, &mut *cold, None, &d, &list, &cx),
                "n = {n}, decision {i}: the board moved the answer"
            );
        }
    }
}

/// The collision `seat_seed = game_seed ^ (seat + 1)` creates across
/// consecutive game seeds, and the harness rule that removes it: a game
/// seed is `splitmix64(base ^ i)`, never `i`.
#[test]
fn consecutive_game_seeds_would_collide_on_a_seat_stream() {
    use gx_policy::seed::seat_seed;
    assert_eq!(seat_seed(2, 0), 3, "game 2 seat 0");
    assert_eq!(seat_seed(1, 1), 3, "game 1 seat 1");
    assert_eq!(seat_seed(0, 2), 3, "game 0 seat 2: one stream, three seats");
    assert_ne!(
        seat_seed(splitmix64(2), 0),
        seat_seed(splitmix64(1), 1),
        "splitmix64 game seeds keep the seats apart"
    );
}
