//! The `Model` contract on `Uniform` (blog 24 "The rules a model keeps
//! inside a search"): shares sum to the pot, a batch equals its rows alone,
//! nothing allocates, and each refusal by name.

gx_alloc::install!();

use gx_encode::rows::ROWS_1;
use gx_infer::model::{
    EvalError, Heads, Model, Obs, ObsError, Out, POT, Scratch, Uniform, equal_shares,
};

const SENTINEL: i32 = -7;

/// State cells, row counts and option rows: `rows/1` for `n` options.
type Bufs = (Vec<i32>, Vec<u16>, Vec<i32>);

fn bufs(n: u16) -> Bufs {
    let opt = ROWS_1.option_cells(usize::from(n));
    (
        vec![0; ROWS_1.cells()],
        vec![0; ROWS_1.blocks.len()],
        vec![0; opt],
    )
}

fn obs(b: &Bufs, n: u16) -> Obs<'_> {
    let (cells, rows, options) = (&b.0[..], &b.1[..], &b.2[..]);
    Obs {
        cells,
        rows,
        options,
        n,
    }
}

/// `u`'s output for `n` options into `cut` fewer cells than it needs, the
/// cells it did not write left at [`SENTINEL`].
fn run(u: &Uniform, n: u16, want: Heads, cut: usize) -> Result<Vec<i32>, EvalError> {
    let info = u.info();
    let b = bufs(n);
    let mut cells = vec![SENTINEL; info.out_cells() - cut];
    let mut s = Scratch::new(info);
    u.eval(&obs(&b, n), want, &mut s, &mut Out { cells: &mut cells })?;
    Ok(cells)
}

#[test]
fn equal_shares_sum_to_the_pot_for_every_seat_count() {
    for k in 1..=8 {
        let mut v = vec![0; k];
        equal_shares(&mut v);
        assert_eq!(v.iter().sum::<i32>(), POT, "{k} seats");
        let q = POT / k as i32;
        assert!(v.iter().all(|&x| x == q || x == q + 1));
    }
}

#[test]
fn uniform_shares_the_pot_and_gives_every_option_logit_zero() {
    for seats in [2u8, 3, 4] {
        let u = Uniform::new(seats, &ROWS_1);
        assert!(u.info().exact);
        let cells = run(&u, 5, u.info().all(), 0).expect("evaluates");
        assert_eq!(cells[..usize::from(seats)].iter().sum::<i32>(), POT);
        let p = u.info().offset(1);
        assert!(cells[p..p + 5].iter().all(|&c| c == 0));
        assert!(
            cells[p + 5..].iter().all(|&c| c == SENTINEL),
            "past n untouched"
        );
    }
}

#[test]
fn a_head_not_wanted_is_not_written() {
    let u = Uniform::new(4, &ROWS_1);
    let want = u.info().want(&["policy"]).expect("listed");
    assert_eq!(want, Heads::one(1));
    let cells = run(&u, 2, want, 0).expect("evaluates");
    assert!(cells[..4].iter().all(|&c| c == SENTINEL));
    assert_eq!(u.info().want(&["value", "clock"]), Err("clock".to_owned()));
}

#[test]
fn a_batch_equals_each_observation_alone() {
    let u = Uniform::new(4, &ROWS_1);
    let info = u.info();
    let ns = [0u16, 3, 7];
    let bs: Vec<Bufs> = ns.iter().map(|&n| bufs(n)).collect();
    let xs: Vec<Obs<'_>> = bs.iter().zip(ns).map(|(b, n)| obs(b, n)).collect();
    let alone: Vec<Vec<i32>> = ns
        .iter()
        .map(|&n| run(&u, n, info.all(), 0).expect("ok"))
        .collect();
    let mut batch = vec![vec![SENTINEL; info.out_cells()]; 3];
    let mut outs: Vec<Out<'_>> = batch.iter_mut().map(|c| Out { cells: c }).collect();
    let mut s = Scratch::new(info);
    u.eval_batch(&xs, info.all(), &mut s, &mut outs)
        .expect("evaluates");
    drop(outs);
    assert_eq!(alone, batch);
    let r = u.eval_batch(&xs[..2], info.all(), &mut s, &mut []);
    assert_eq!(r, Err(EvalError::Batch));
}

#[test]
fn eval_allocates_nothing() {
    let u = Uniform::new(4, &ROWS_1);
    let info = u.info();
    let b = bufs(4);
    let mut s = Scratch::new(info);
    let mut cells = vec![0; info.out_cells()];
    let want = info.all();
    let armed = gx_alloc::check::arm();
    let r = u.eval(&obs(&b, 4), want, &mut s, &mut Out { cells: &mut cells });
    assert_eq!(armed.disarm(), 0, "no allocation inside an eval");
    r.expect("evaluates");
}

#[test]
fn each_eval_refusal_by_name() {
    let u = Uniform::new(4, &ROWS_1);
    let all = u.info().all();
    assert_eq!(run(&u, 1, Heads::one(5), 0), Err(EvalError::Head(5)));
    let need = u.info().out_cells();
    assert_eq!(
        run(&u, 1, all, 1),
        Err(EvalError::Out {
            need,
            have: need - 1
        })
    );
    let max = gx_infer::model::most(ROWS_1.options.rows);
    assert_eq!(run(&u, max + 1, all, 0), Err(EvalError::Obs));
}

#[test]
fn the_uniform_file_carries_its_digest() {
    let b = Uniform::file(4, &ROWS_1);
    assert_eq!(&b[..8], b"gxnet/2\0");
    assert_eq!(b.len() % 64, 0);
    let d = u64::from_le_bytes(b[16..24].try_into().expect("8 bytes"));
    assert_eq!(d, gx_infer::file::fnv(&b[24..]));
    assert_eq!(d, Uniform::new(4, &ROWS_1).info().digest);
    assert_ne!(d, Uniform::new(3, &ROWS_1).info().digest);
}

#[test]
fn uniform_answers_only_seat_shares_and_option_logits() {
    let mut info = Uniform::new(4, &ROWS_1).info().clone();
    assert!(Uniform::from_info(info.clone(), &ROWS_1).is_ok());
    info.heads[1].len += 1;
    assert_eq!(
        Uniform::from_info(info, &ROWS_1).err(),
        Some("policy".to_owned())
    );
}

#[test]
fn obs_check_refuses_each_misfit_by_name() {
    let s = &ROWS_1;
    let mut good = bufs(3);
    good.1[0] = 1;
    assert_eq!(obs(&good, 3).check(s), Ok(()));
    let bad = |f: &dyn Fn(&mut Bufs, &mut u16)| {
        let (mut b, mut n) = (good.clone(), 3);
        f(&mut b, &mut n);
        obs(&b, n).check(s).err()
    };
    let (blocks, cells) = (s.blocks.len(), s.cells());
    let have = blocks + 1;
    let e = ObsError::Blocks { need: blocks, have };
    assert_eq!(bad(&|b, _| b.1.push(0)), Some(e));
    let have = cells - 1;
    let e = ObsError::Cells { need: cells, have };
    assert_eq!(bad(&|b, _| b.0.truncate(have)), Some(e));
    let e = ObsError::Rows { block: 0, rows: 2 };
    assert_eq!(bad(&|b, _| b.1[0] = 2), Some(e));
    let e = ObsError::Rows { block: 1, rows: 9 };
    assert_eq!(bad(&|b, _| b.1[1] = 9), Some(e));
    assert_eq!(bad(&|_, n| *n = 1025), Some(ObsError::Count(1025)));
    let need = s.option_cells(3);
    let e = ObsError::Options {
        need,
        have: need - 1,
    };
    assert_eq!(bad(&|b, _| b.2.truncate(need - 1)), Some(e));
    assert_eq!(
        bad(&|_, n| *n = 4),
        Some(ObsError::Options {
            need: need + 11,
            have: need
        })
    );
}
