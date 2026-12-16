//! `--checks` and an evaluation corpus: over games whose result nothing on
//! the board tells, the best held-out check is kept and not the last step;
//! the check reads the game's result whatever the fit trains toward, and is
//! the same at any thread count; an evaluation corpus changes no step.

gx_alloc::install!();

use gx_encode::rows::SEAT2_W;
use gx_log::game::End;
use gx_simd::Level;
use gx_train::corpus::{Corpus, Record};
use gx_train::fit::best::result_loss;
use gx_train::fit::{self, Data, Policy, Settings, Value};

/// `games` one-record games of two seats, the board and the winner drawn
/// apart from each other from each game's seed (`first` on).
fn corpus(first: u64, games: u64) -> Corpus {
    let width = usize::from(SEAT2_W);
    let records = (first..first + games).map(|g| {
        let draw = |k: u64, n: u64| (g.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(9) >> k) % n;
        let mut cells = vec![1 + draw(3, 20) as i32, 1, 0, 0, 2, 0, 0];
        for seat in 0..2u64 {
            let mut row = vec![0; width];
            let n = |k: u64, most: u64| draw(7 * seat + k, most) as i32;
            (row[0], row[2], row[8], row[9]) = (seat as i32, n(5, 60), n(11, 9), n(17, 90));
            cells.extend(row);
        }
        let win = usize::from(fit::held_out(g ^ 0xa5a5, 0.5));
        let mut shares = vec![0u64; 2];
        shares[win] = 1_000;
        Record {
            seed: g,
            rotation: 0,
            seat: 0,
            end: End::Over,
            keyed: false,
            rows: vec![1, 2, 0, 0],
            cells,
            n: 0,
            options: Vec::new(),
            visits: Vec::new(),
            root: vec![500; 2],
            shares,
            turn: 5,
            end_turn: 9,
            place2: vec![2, 4],
            left: vec![0; 2],
            opt_q: Vec::new(),
            opt_prior: Vec::new(),
            cand: Vec::new(),
        }
    });
    Corpus {
        seats: 2,
        one: 1_000,
        digests: vec![1],
        key: 1,
        cached: false,
        records: records.collect(),
    }
}

fn settings(checks: u32) -> Settings {
    Settings {
        threads: 4,
        epochs: 40,
        float_epochs: 30,
        batch: 16,
        lr: 3e-3,
        policy: Policy::None,
        checks,
        ..Settings::default()
    }
}

#[test]
fn the_best_check_is_kept_not_the_last_step() {
    let (plain, checked) = (settings(0), settings(2));
    let d = Data::new(&corpus(0, 160), &plain).expect("reads");
    let at: Vec<usize> = (0..d.held.len()).collect();
    let held = |p: &_| {
        let loss = |threads| result_loss(Level::detect(), &plain.net, p, &d, &at, threads);
        let l = loss(1).expect("evaluates");
        assert_eq!(loss(7).expect("evaluates"), l, "at any thread count");
        l
    };
    let mut best = Vec::new();
    let last = fit::fit(Level::detect(), &plain, &d, &mut |e| best.push(e.best)).expect("fits");
    assert!(best.iter().all(Option::is_none), "no checks by default");
    best.clear();
    let kept = fit::fit(Level::detect(), &checked, &d, &mut |e| best.push(e.best)).expect("fits");
    let (loss, step) = best[best.len() - 1].expect("a best check");
    assert_eq!(held(&kept), loss);
    assert!(loss < held(&last), "better than the last step");
    let steps = d.train.len().div_ceil(16) * 40;
    assert!((1..steps).contains(&step), "step {step} of {steps}");
    for threads in [1, 8] {
        let s = Settings { threads, ..checked };
        let mut best_t = None;
        let p_t = fit::fit(Level::detect(), &s, &d, &mut |e| best_t = e.best).expect("fits");
        assert_eq!(p_t.digest(), kept.digest(), "threads={threads}");
        assert_eq!(best_t, Some((loss, step)), "threads={threads}");
    }
}

/// Trained toward a flat root value, the target's own loss is at its floor
/// whatever the result; the check still reads the result.
#[test]
fn a_check_reads_the_games_result_not_the_fitted_target() {
    let s = Settings {
        value: Value::Root,
        epochs: 2,
        ..settings(1)
    };
    let d = Data::new(&corpus(0, 160), &s).expect("reads");
    assert!(d.held.iter().all(|&i| d.value[i] == [0.5, 0.5]));
    assert!(
        d.results
            .iter()
            .all(|r| *r == [1.0, 0.0] || *r == [0.0, 1.0])
    );
    let at: Vec<usize> = (0..d.held.len()).collect();
    let mut best = None;
    let p = fit::fit(Level::detect(), &s, &d, &mut |e| best = e.best).expect("fits");
    let l = result_loss(Level::detect(), &s.net, &p, &d, &at, 2).expect("evaluates");
    assert_eq!(best.expect("a check").0, l);
}

#[test]
fn an_evaluation_corpus_is_only_read() {
    let s = Settings {
        epochs: 4,
        ..settings(0)
    };
    let all = Settings { holdout: 1.0, ..s };
    let plain = Data::new(&corpus(0, 80), &s).expect("reads");
    let eval = Data::new(&corpus(1_000, 30), &all).expect("reads");
    let mut with = plain.clone();
    with.hold(eval).expect("held");
    assert_eq!(with.train, plain.train);
    assert_eq!(with.held.len(), plain.held.len() + 30);
    assert_eq!(with.results.len(), with.held.len());
    let run = |d: &Data| fit::fit(Level::detect(), &s, d, &mut |_| {}).expect("fits");
    assert_eq!(run(&plain).digest(), run(&with).digest(), "the same steps");
    assert!(with.hold(plain).is_err(), "a corpus with training records");
}
