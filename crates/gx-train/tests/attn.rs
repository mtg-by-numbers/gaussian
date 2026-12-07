//! Unit and integration tests for `attn/1` (`Perceiver / ISAB`) training:
//! 1. Finite-difference gradient check (`N > 0` with policy + all 4 M4 aux heads
//!    + `val_drop` + `val_smooth`, and `N == 0` empty board).
//! 2. End-to-end synthetic train -> `.gxn` export -> `gx_infer::load` ->
//!    `gx_infer::kit::check`, thread-count determinism, and `f32`-vs-`i8`
//!    agreement check.

gx_alloc::install!();

use gx_encode::Registry;
use gx_encode::rows::ROWS_2;
use gx_infer::attn::Cfg;
use gx_infer::file::Archs;
use gx_infer::kit::{check, fixed};
use gx_simd::Level;
use gx_train::attn::data::{decode_i32s, encode_i32s};
use gx_train::attn::fit::{AttnData, AttnSettings, evaluate_parallel, fit, report};
use gx_train::attn::input::{AttnTarget, InputScratch, InputV3};
use gx_train::attn::model::{AttnWork, forward, loss_grad};
use gx_train::attn::param::AttnParams;
use gx_train::attn::{AttnTrainCfg, quant};
use gx_train::corpus::{Corpus, Record};

fn small_cfg() -> Cfg {
    Cfg {
        k_latents: 2,
        d_model: 8,
        n_heads: 2,
        d_seat: 8,
        h_trunk: 8,
        d_opt: 8,
        d_pol: 8,
        attn_shift: 12,
    }
}

fn check_grad_sample(cfg: Cfg, x: &InputV3, t: &AttnTarget<'_>, train_cfg: &AttnTrainCfg) {
    let lv = Level::SCALAR;
    let mut p = AttnParams::init(cfg, 42);
    // Slightly perturb LayerNorm gamma/beta away from boundary and scale weights
    // down so activations stay smoothly inside clamp interiors for finite-diff.
    for v in &mut p.data {
        *v *= 0.4;
    }
    for v in p.slice_mut(p.layout.ln_attn.beta) {
        *v = 0.5;
    }
    for v in p.slice_mut(p.layout.ln_ffn.beta) {
        *v = 0.5;
    }
    for v in p.slice_mut(p.layout.ln_trunk.beta) {
        *v = 0.5;
    }

    let mut g = AttnParams::zeros(cfg);
    let mut w = AttnWork::default();
    let _ = loss_grad(lv, train_cfg, &p, x, t, &mut w, &mut g).expect("loss_grad");

    let eps = 5e-4f32;
    let mut max_err = 0.0f32;
    let mut worst_idx = 0usize;
    let mut checked = 0usize;
    let mut skipped_kink = 0usize;

    for i in 0..p.data.len() {
        let orig = p.data[i];
        p.data[i] = orig + eps;
        let lp = forward(lv, train_cfg, &p, x, t, &mut w)
            .expect("fwd+")
            .total(train_cfg);
        p.data[i] = orig - eps;
        let lm = forward(lv, train_cfg, &p, x, t, &mut w)
            .expect("fwd-")
            .total(train_cfg);
        p.data[i] = orig;

        let num = (lp - lm) / (2.0 * eps);
        let ana = g.data[i];
        let err = (num - ana).abs();
        let denom = 1.0f32.max(num.abs()).max(ana.abs());
        let rel = err / denom;
        // If central diff differs, check if one-sided diff matches (ReLU/clamp/max kink).
        if rel > 1e-3 {
            let l0 = forward(lv, train_cfg, &p, x, t, &mut w)
                .expect("fwd0")
                .total(train_cfg);
            let fwd_d = (lp - l0) / eps;
            let bwd_d = (l0 - lm) / eps;
            let best_one_sided = (fwd_d - ana).abs().min((bwd_d - ana).abs()) / denom;
            if best_one_sided < 1e-3 {
                skipped_kink += 1;
                continue;
            }
        }
        if rel > max_err {
            max_err = rel;
            worst_idx = i;
        }
        checked += 1;
    }
    assert!(checked > p.data.len() / 2, "too many kinks: {skipped_kink}");
    assert!(
        max_err < 1e-3,
        "gradcheck failed: max rel err {max_err:.6} at param {worst_idx} (ana={:.6})",
        g.data[worst_idx]
    );
}

#[test]
fn gradcheck_full_n_gt_0_with_m4_aux_and_dropout() {
    let cfg = small_cfg();
    let obs = fixed(&ROWS_2, 0);
    let mut x = InputV3::new(&obs.obs(), 4, None).expect("InputV3");
    assert!(x.objs >= 5 && x.seats > 0 && x.opts >= 3);
    x.objs = 5;
    x.feats.truncate(5 * 72);
    x.opts = 3;
    x.opt.truncate(3 * 32);
    x.refs.truncate(3);
    x.refs[0] = [0, 1, u16::MAX];
    x.refs[1] = [2, u16::MAX, 3];
    x.refs[2] = [4, 0, 1];
    x.opt_seats.truncate(3);

    let m = x.seats;
    let n_opts = x.opts;
    let val_t: Vec<f32> = (0..m)
        .map(|i| {
            if i == 0 {
                0.7
            } else {
                0.3 / (m - 1).max(1) as f32
            }
        })
        .collect();
    let pol_t: Vec<f32> = (0..n_opts)
        .map(|i| {
            if i == 0 {
                0.6
            } else {
                0.4 / (n_opts - 1).max(1) as f32
            }
        })
        .collect();
    let p2_t: Vec<f32> = (0..m)
        .map(|i| (m - i) as f32 / (m * (m + 1) / 2) as f32)
        .collect();
    let surv_t: Vec<f32> = (0..m).map(|i| 0.2 + 0.2 * i as f32).collect();
    let lead4_t: Vec<f32> = (0..m).map(|i| -0.3 + 0.25 * i as f32).collect();
    let opt_q_t: Vec<f32> = (0..n_opts).map(|i| 0.1 + 0.3 * i as f32).collect();
    let opt_q_mask: Vec<bool> = (0..n_opts).map(|i| i % 2 == 0).collect();

    let target = AttnTarget {
        value: &val_t,
        policy: &pol_t,
        place2: &p2_t,
        surv: &surv_t,
        lead4: &lead4_t,
        opt_q: &opt_q_t,
        opt_q_mask: &opt_q_mask,
        drop_seed: Some(12345),
    };
    let train_cfg = AttnTrainCfg {
        model: cfg,
        val_w: 0.25,
        pol_w: 1.0,
        val_drop: 0.35,
        val_smooth: 0.15,
        val_mix: 0.25,
        aux: true,
        aux_place2_w: 0.5,
        aux_surv_w: 0.25,
        aux_lead4_w: 0.3,
        aux_opt_q_w: 0.25,
    };
    check_grad_sample(cfg, &x, &target, &train_cfg);
}

#[test]
fn gradcheck_empty_board_n_eq_0() {
    let cfg = small_cfg();
    let obs = fixed(&ROWS_2, 0);
    let mut x = InputV3::new(&obs.obs(), 4, None).expect("InputV3");
    x.objs = 0;
    x.feats.clear();
    x.refs.fill([u16::MAX; 3]);

    let m = x.seats;
    let val_t: Vec<f32> = vec![1.0 / m as f32; m];
    let surv_t: Vec<f32> = vec![0.5; m];
    let target = AttnTarget {
        value: &val_t,
        policy: &[],
        place2: &[],
        surv: &surv_t,
        lead4: &[],
        opt_q: &[],
        opt_q_mask: &[],
        drop_seed: None,
    };
    let train_cfg = AttnTrainCfg {
        model: cfg,
        aux: true,
        ..AttnTrainCfg::default()
    };
    check_grad_sample(cfg, &x, &target, &train_cfg);
}

fn synthetic_corpus(games: u64) -> Corpus {
    let one = 10_000u64;
    let seats = 4u8;
    let mut records = Vec::new();
    for g in 0..games {
        let winner = (g % 4) as usize;
        let mut shares = vec![0u64; 4];
        shares[winner] = one;
        let mut place2 = vec![4u8, 6, 8, 2];
        place2.rotate_right(winner);
        let left = vec![if winner == 0 { 0 } else { 10 }, 12, 14, 0];

        for turn in [1u32, 3, 5, 8, 12, 16] {
            let owned = fixed(&ROWS_2, ((g + u64::from(turn)) % 2) as u8);
            let mut packed_cells = Vec::new();
            for (bi, (b, &r)) in ROWS_2.blocks.iter().zip(&owned.rows).enumerate() {
                let off = ROWS_2.offset(bi);
                let len = b.width() * usize::from(r);
                packed_cells.extend_from_slice(&owned.cells[off..off + len]);
            }
            let n_opts = usize::from(owned.n);
            let mut visits = vec![1u32; n_opts];
            let mut opt_q = vec![2_500i64; n_opts];
            if n_opts > 0 {
                let best = ((g as usize) + (turn as usize)) % n_opts;
                visits[best] = 16;
                opt_q[best] = 7_500;
            }
            let mut root = vec![1_500i64; 4];
            root[winner] = 5_500;

            records.push(Record {
                seed: 100 + g,
                rotation: 0,
                seat: (turn % 4) as u8,
                rows: owned.rows.clone(),
                cells: packed_cells,
                n: owned.n,
                options: owned.options.clone(),
                visits,
                root,
                shares: shares.clone(),
                turn,
                end_turn: 18,
                place2: place2.clone(),
                left: left.clone(),
                opt_q,
            });
        }
    }
    Corpus {
        seats,
        one,
        digests: vec![1],
        key: 1,
        cached: false,
        records,
    }
}

#[test]
fn end_to_end_train_export_kit_check_and_determinism() {
    let lv = Level::SCALAR;
    let train_c = synthetic_corpus(6);
    let eval_c = synthetic_corpus(2);
    let mut s = AttnSettings {
        seed: 7,
        epochs: 3,
        batch: 8,
        lr: 5e-3,
        threads: 1,
        agree: 16,
        cfg: AttnTrainCfg {
            model: Cfg::DEFAULT,
            ..AttnTrainCfg::default()
        },
        ..AttnSettings::default()
    };

    let data = AttnData::from_split(&train_c, &eval_c, &s, None).expect("AttnData");
    assert!(
        data.targets.iter().any(|t| !t.lead4().is_empty()),
        "multi-turn games must produce +4T lead4 targets"
    );
    assert!(
        data.targets.iter().any(|t| !t.place2().is_empty()),
        "must produce place2 targets"
    );
    assert!(
        data.targets.iter().any(|t| !t.surv().is_empty()),
        "must produce surv targets"
    );

    // Verify on-the-fly ObsArena encoding is bit-identical to InputV3::new.
    let mut sc = InputScratch::default();
    for (idx, r) in train_c.records.iter().enumerate() {
        data.encode_sample(idx, &mut sc).expect("encode_sample");
        let direct = InputV3::new(&r.obs().obs(), 4, None).expect("InputV3::new");
        assert_eq!(sc.input, direct, "on-the-fly InputV3 mismatch at {idx}");
    }

    let mut epochs_t1 = Vec::new();
    let p1 = fit(lv, &s, &data, |e| epochs_t1.push(*e)).expect("fit t=1");
    assert!(
        epochs_t1.iter().any(|e| e.best),
        "best_epoch=true with held-out data must mark at least one best epoch"
    );
    s.threads = 4;
    let mut epochs_t4 = Vec::new();
    let p4 = fit(lv, &s, &data, |e| epochs_t4.push(*e)).expect("fit t=4");
    assert_eq!(
        p1.digest(),
        p4.digest(),
        "attn/1 fit must be bit-identical across thread counts"
    );
    assert_eq!(
        epochs_t1, epochs_t4,
        "parallel eval metrics and best-epoch flags must be bit-identical across thread counts"
    );

    // Verify evaluate_parallel determinism directly.
    let ev1 = evaluate_parallel(lv, &p1, &data, &data.held, 1).expect("eval t=1");
    let ev4 = evaluate_parallel(lv, &p1, &data, &data.held, 4).expect("eval t=4");
    assert_eq!(ev1, ev4, "evaluate_parallel must be bit-identical 1 vs 4");

    // Verify stride=2 halves training samples per game while keeping full held-out set and exact lead4.
    let s_stride = AttnSettings {
        stride: 2,
        best_epoch: false,
        ..s
    };
    let data_s2 = AttnData::from_split(&train_c, &eval_c, &s_stride, None).expect("stride=2");
    assert_eq!(data_s2.train.len(), data.train.len() / 2);
    assert_eq!(data_s2.held.len(), data.held.len());
    assert!(
        data_s2.targets.iter().any(|t| !t.lead4().is_empty()),
        "strided dataset must preserve exact +4T lead4 targets"
    );
    // Check that kept sample 0 of game 0 has identical lead4 to stride=1.
    assert_eq!(data_s2.targets[0].lead4(), data.targets[0].lead4());
    let mut no_best_eps = Vec::new();
    let _ = fit(lv, &s_stride, &data_s2, |e| no_best_eps.push(*e)).expect("fit no_best");
    assert!(
        no_best_eps.iter().all(|e| !e.best),
        "best_epoch=false must not mark epochs as best"
    );

    let rep = report(lv, &data, &p1, "attn-test").expect("report");
    let loaded = gx_infer::load(&rep.file, &Registry::builtin(), &Archs::for_level(lv))
        .expect("gx_infer::load");
    check(loaded.as_ref(), &ROWS_2, &[]).expect("kit::check must pass on exported attn/1 .gxn");

    // Verify f32 vs i8 quantization agreement is tight
    assert!(rep.agree.observations > 0);
    assert!(
        rep.agree.share_mean < 500.0,
        "f32 vs i8 share_mean too large: {}",
        rep.agree
    );
    // Also verify quant::load helper works
    let _ = quant::load(&rep.file, lv).expect("quant::load");
}

#[test]
fn obs_arena_i32_codec_roundtrip() {
    let mut src = Vec::new();
    src.extend(core::iter::repeat_n(0, 150)); // multi-chunk zero run (> 64)
    src.extend(-40..=40); // inline small ints + boundaries
    src.extend([
        0,
        32,
        255,
        256,
        16_383,
        16_384,
        -33,
        -1000,
        i32::MIN,
        i32::MAX,
    ]);
    src.push(0);

    let mut encoded = Vec::new();
    encode_i32s(&src, &mut encoded);
    assert!(
        encoded.len() < src.len() * 2,
        "codec should compress sparse rows/2 data (got {} bytes for {} i32s)",
        encoded.len(),
        src.len()
    );
    let mut decoded = Vec::new();
    decode_i32s(&encoded, &mut decoded).expect("decode_i32s");
    assert_eq!(decoded, src);
}
