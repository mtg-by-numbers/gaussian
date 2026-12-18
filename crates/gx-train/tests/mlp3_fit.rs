//! End-to-end tests for `gx_train::mlp3::fit`: `ROWS_2` + `--value td:0.7:8`
//! float/QAT, thread invariance (`1 == 4`), `zero_rows2_untrained` masking,
//! `.gxm3` warm-start, and `ROWS_4` keyed tables + `EDGE_DISABLED` `kit::check`.

gx_alloc::install!();

use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_infer::kit::{check, fixed};
use gx_infer::mlp3::{Cfg, EDGE_DISABLED, FRONT_KEYED, FRONT_NO_FACTS};
use gx_simd::Level;
use gx_train::attn::data::AttnData;
use gx_train::corpus::{Corpus, Record};
use gx_train::fit::{LrDecay, Policy, Value};
use gx_train::mlp3::{Mlp3Params, Mlp3Settings, Mlp3TrainCfg, fit, fit_from, load, report};

fn small_cfg(edge_shift: u8, cards: u32, opts: u32) -> Cfg {
    Cfg { d_obj: 8, d_hid: 16, d_opt: 8, d_pol: 8, pool_shift: 2, edge_shift, ctx_shift: 2, opt_shift: 0, cards, opts }
}

fn synthetic_corpus(games: u64, keyed: bool) -> Corpus {
    let (schema, one, mut records) = (if keyed { &ROWS_4 } else { &ROWS_2 }, 10_000u64, Vec::new());
    for g in 0..games {
        let (winner, mut shares) = ((g % 4) as usize, vec![0u64; 4]);
        shares[winner] = one;
        for turn in [1u32, 4, 8] {
            let owned = fixed(schema, ((g + u64::from(turn)) % 2) as u8);
            let mut packed = Vec::new();
            for (bi, (b, &r)) in schema.blocks.iter().zip(&owned.rows).enumerate() {
                let off = schema.offset(bi);
                packed.extend_from_slice(&owned.cells[off..off + b.width() * usize::from(r)]);
            }
            let n_opts = usize::from(owned.n);
            let (mut visits, mut opt_q, mut root) = (vec![1u32; n_opts], vec![2_500i64; n_opts], vec![1_500i64; 4]);
            if n_opts > 0 {
                let best = (g as usize + turn as usize) % n_opts;
                (visits[best], opt_q[best]) = (16, 7_500);
            }
            root[winner] = 5_500;
            records.push(Record {
                keyed,
                seed: 200 + g,
                rotation: 0,
                seat: (turn % 4) as u8,
                end: gx_log::game::End::Over,
                rows: owned.rows,
                cells: packed,
                n: owned.n,
                options: owned.options,
                visits,
                root,
                shares: shares.clone(),
                turn,
                end_turn: 12,
                place2: vec![2, 4, 6, 8],
                left: vec![0, 6, 8, 10],
                opt_q,
                opt_prior: vec![(one / n_opts.max(1) as u64) as u32; n_opts],
                cand: vec![true; n_opts],
            });
        }
    }
    Corpus { seats: 4, one, digests: vec![1], key: 1, cached: false, records }
}

#[test]
fn rows2_td_float_qat_thread_invariant_masked_and_passes_kit() {
    let corpus = synthetic_corpus(10, false);
    let mut s = Mlp3Settings {
        seed: 7,
        epochs: 2,
        float_epochs: 1,
        batch: 8,
        lr: 5e-3,
        lr_decay: LrDecay::Cosine,
        grad_clip: 1.0,
        weight_decay: 1e-3,
        holdout: 0.3,
        threads: 1,
        agree: 8,
        value: Some(Value::td()),
        policy: Policy::Visits,
        cfg: Mlp3TrainCfg { model: small_cfg(0, 0, 0), without_facts: true, ..Mlp3TrainCfg::default() },
        ..Mlp3Settings::default()
    };
    let d = AttnData::from_corpus(&corpus, &s.to_attn_settings(), None).expect("data");
    let mut eps = Vec::new();
    let p1 = fit(Level::SCALAR, &s, &d, |e| eps.push(*e)).expect("fit t1");
    assert_eq!((eps.len(), eps[0].quant, eps[1].quant), (2, false, true));

    s.threads = 4;
    let p4 = fit(Level::SCALAR, &s, &d, |_| {}).expect("fit t4");
    assert_eq!(p1.digest(), p4.digest(), "threads=1 and threads=4 must match");

    let l = p1.layout;
    assert!(p1.dense(l.obj_in).0.chunks_exact(l.obj_in.k).all(|r| r[48..66].iter().all(|&v| v == 0.0)));
    assert!(p1.dense(l.seat_enc).0.chunks_exact(l.seat_enc.k).all(|r| r[28] == 0.0));

    let r = report(Level::SCALAR, &d, &p1, true, "mlp3-fit-test", 2).expect("report");
    assert!(r.agree.observations > 0);
    for lv in Level::detect().available() {
        let m = load(&r.file, lv).expect("load");
        assert_eq!(m.info().front, FRONT_NO_FACTS);
        assert!(check(m.as_ref(), &ROWS_2, &[]).expect("kit").gold);
    }

    let p_ck = Mlp3Params::load_checkpoint(&p1.save_checkpoint()).expect("load ckpt");
    let s1 = Mlp3Settings { epochs: 1, float_epochs: 0, threads: 1, ..s };
    let w1 = fit_from(Level::SCALAR, &s1, &d, p_ck.clone(), |_| {}).expect("warm t1");
    let w4 = fit_from(Level::SCALAR, &Mlp3Settings { threads: 4, ..s1 }, &d, p_ck, |_| {}).expect("warm t4");
    assert_eq!(w1.digest(), w4.digest());
}

#[test]
fn rows4_keyed_tables_and_edge_disabled_fit_and_pass_kit() {
    let corpus = synthetic_corpus(8, true);
    let s = Mlp3Settings {
        seed: 13,
        epochs: 2,
        float_epochs: 1,
        batch: 8,
        lr: 5e-3,
        holdout: 0.25,
        threads: 2,
        agree: 6,
        cfg: Mlp3TrainCfg { model: small_cfg(EDGE_DISABLED, 32, 32), without_facts: false, ..Mlp3TrainCfg::default() },
        ..Mlp3Settings::default()
    };
    let d = AttnData::from_corpus(&corpus, &s.to_attn_settings(), None).expect("data");
    let p = fit(Level::SCALAR, &s, &d, |_| {}).expect("fit rows4");
    let p1 = fit(Level::SCALAR, &Mlp3Settings { threads: 1, ..s }, &d, |_| {}).expect("fit rows4 t1");
    assert_eq!(p.digest(), p1.digest(), "keyed rows/4 fit must match across thread counts");
    let l = p.layout;
    assert!(p.slice(l.card_table).iter().any(|&v| v != 0.0) && p.slice(l.opt_table).iter().any(|&v| v != 0.0));
    let mut q_ref = gx_train::mlp3::Mlp3Quant::new(&Mlp3Params::init(l.cfg, 1).expect("init")).expect("q0");
    let active_c: Vec<usize> = (0..l.cfg.cards as usize)
        .filter(|&r| p.slice(l.card_table)[r * l.cfg.d_obj..(r + 1) * l.cfg.d_obj].iter().any(|&v| v != 0.0))
        .collect();
    let active_o: Vec<usize> = (0..l.cfg.opts as usize)
        .filter(|&r| p.slice(l.opt_table)[r * l.cfg.d_opt..(r + 1) * l.cfg.d_opt].iter().any(|&v| v != 0.0))
        .collect();
    q_ref.refresh_at(Level::detect(), &p, true, Some([&active_c, &active_o])).expect("refresh_at");
    let q_new = gx_train::mlp3::Mlp3Quant::new(&p).expect("q_new");
    assert_eq!(q_ref.deq.digest(), q_new.deq.digest());
    assert_eq!(q_ref.payloads(), q_new.payloads());
    let r = report(Level::SCALAR, &d, &p, false, "mlp3-rows4-test", 2).expect("report");
    let m = load(&r.file, Level::detect()).expect("load");
    assert_eq!(m.info().front, FRONT_KEYED);
    assert!(check(m.as_ref(), &ROWS_4, &[]).expect("kit").gold);
}

#[test]
fn grad_clip_is_thread_count_invariant_across_rows2_and_rows4() {
    for (keyed, cards, opts) in [(false, 0u32, 0u32), (true, 32, 32)] {
        let corpus = synthetic_corpus(10, keyed);
        let base = Mlp3Settings {
            seed: 19,
            epochs: 2,
            float_epochs: 1,
            batch: 6,
            lr: 5e-3,
            grad_clip: 0.05,
            holdout: 0.2,
            agree: 4,
            cfg: Mlp3TrainCfg {
                model: small_cfg(EDGE_DISABLED, cards, opts),
                without_facts: !keyed,
                ..Mlp3TrainCfg::default()
            },
            ..Mlp3Settings::default()
        };
        let d = AttnData::from_corpus(&corpus, &base.to_attn_settings(), None).expect("data");
        let d1 = fit(Level::SCALAR, &Mlp3Settings { threads: 1, ..base }, &d, |_| {}).expect("t1").digest();
        for th in [3, 8] {
            let dt = fit(Level::SCALAR, &Mlp3Settings { threads: th, ..base }, &d, |_| {}).expect("th").digest();
            assert_eq!(d1, dt, "grad_clip digest mismatch (keyed={keyed}, threads={th})");
        }
    }
}
