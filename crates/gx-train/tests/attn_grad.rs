//! Gradient tests for `attn/1` (`Perceiver / ISAB`) training: a finite-difference
//! check with `N > 0` (policy, all 4 M4 aux heads, `val_drop` and `val_smooth`) and
//! with `N == 0`, an empty board. The end-to-end tests are in `tests/attn.rs`.

gx_alloc::install!();

use gx_encode::rows::ROWS_2;
use gx_infer::attn::Cfg;
use gx_infer::kit::fixed;
use gx_simd::Level;
use gx_train::attn::AttnTrainCfg;
use gx_train::attn::input::{AttnTarget, InputV3};
use gx_train::attn::model::{AttnWork, forward, loss_grad};
use gx_train::attn::param::AttnParams;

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
    full_case(&[]);
}

/// A masked-out option row takes no part in the policy softmax: the gradient
/// check holds with row 1 off.
#[test]
fn gradcheck_full_with_a_masked_policy_row() {
    full_case(&[true, false, true]);
}

fn full_case(mask: &[bool]) {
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
        .map(|i| match (i, mask.get(i)) {
            (_, Some(false)) => 0.0,
            (0, _) => 0.6,
            _ => 0.4 / (n_opts - 1).max(1) as f32,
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
        policy_mask: mask,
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
        policy_mask: &[],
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
