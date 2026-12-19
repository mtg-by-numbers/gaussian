//! Central finite-difference gradient checks and Float/QAT Adam overfit tests
//! across all 9 dense layers, trunk `LayerNorm`, `rows/4` tables, `EdgesV3`
//! (`edge_shift=0/1/EDGE_DISABLED`), all 3 policy heads, masking, and Brier loss.

gx_alloc::install!();

use gx_encode::rows::ROWS_4;
use gx_encode::rows::v3::{NO_OBJ, NO_SEAT, OBJ3_CARDLIB_DIM, OBJ3_DIM, OPT3_DIM};
use gx_infer::kit::fixed;
use gx_infer::mlp3::{Cfg, EDGE_DISABLED};
use gx_simd::Level;
use gx_simd::f32::{AdamCfg, adam_step};
use gx_train::mlp3::{
    BatchWork, Mlp3Input, Mlp3Loss, Mlp3Params, Mlp3Quant, Mlp3Target, Mlp3TrainCfg, Mlp3Work,
    forward, loss_grad, loss_grad_batch,
};

fn small_cfg(edge_shift: u8, opt_shift: u8, cards: u32, opts: u32) -> Cfg {
    Cfg { d_obj: 4, d_hid: 8, d_opt: 4, d_pol: 4, pool_shift: 2, edge_shift, ctx_shift: 2, opt_shift, cards, opts }
}

struct Sample {
    x: Mlp3Input,
    val: Vec<f32>,
    pol: Vec<f32>,
    mask: Vec<bool>,
}

impl Sample {
    fn target(&self) -> Mlp3Target<'_> {
        Mlp3Target { value: &self.val, policy: &self.pol, policy_mask: &self.mask }
    }
}

fn make_rich_sample(dk_col: u8, topic_col: u8, keyed: bool, masked: bool) -> Sample {
    let owned = fixed(&ROWS_4, 0);
    let mut x = Mlp3Input::new(&owned.obs(), 4, None, keyed).expect("Mlp3Input");
    assert!(x.objs >= 5 && x.seats == 4 && x.opts >= 3);
    x.objs = 5;
    x.feats.truncate(5 * 72);
    x.groups = vec![0, 1, 3, 6, 9];
    x.obj_attached = vec![NO_OBJ, 0, NO_OBJ, NO_OBJ, NO_OBJ];
    x.obj_blocking = vec![NO_OBJ, NO_OBJ, 0, NO_OBJ, NO_OBJ];
    x.obj_attack_seat = vec![1, NO_SEAT, 2, NO_SEAT, 0];
    x.targets = vec![(4, 0), (4, 3)];
    x.posing_obj = 4;
    if keyed {
        x.keys = vec![101, 202, 303, 404, 505];
    }
    x.opts = 3;
    x.opt.truncate(3 * OPT3_DIM);
    for j in 0..3 {
        (x.opt[j * OPT3_DIM + 15], x.opt[j * OPT3_DIM + 22]) = (dk_col, topic_col);
    }
    x.refs = vec![[0, 1, NO_OBJ], [2, NO_OBJ, 3], [4, 0, 1]];
    x.opt_seats = vec![[1, 0], [2, 0], [NO_SEAT, 0]];
    if keyed {
        x.opt_keys = vec![(101, (1, 0, 0, 0)), (202, (2, 1, 0, 0)), (303, (3, 0, 1, 0))];
    }
    let val = vec![0.55, 0.20, 0.15, 0.10];
    let pol = if masked { vec![0.70, 0.30, 0.0] } else { vec![0.60, 0.25, 0.15] };
    let mask = if masked { vec![true, true, false] } else { Vec::new() };
    Sample { x, val, pol, mask }
}

fn check_grad_multi(cfg: Cfg, samples: &[Sample], tc: &Mlp3TrainCfg) {
    let lv = Level::SCALAR;
    let obj_dim = tc.obj_dim();
    let mut p = Mlp3Params::init_with_obj_dim(cfg, obj_dim, 42).expect("init");
    p.data.iter_mut().for_each(|v| *v *= 0.35);
    let l = p.layout;
    p.slice_mut(l.ln_trunk.beta).fill(0.5);
    for (sp, mul) in [(l.card_table, 37usize), (l.opt_table, 29)] {
        for (i, v) in p.slice_mut(sp).iter_mut().enumerate() {
            *v = (((i * mul) % 17) as f32 - 8.0) * 0.02;
        }
    }
    let (mut g, mut w) = (
        Mlp3Params::zeros_with_obj_dim(cfg, obj_dim).expect("zeros"),
        Mlp3Work::default(),
    );
    for s in samples {
        let t = s.target();
        let _ = loss_grad(lv, tc, (&p, None), (&s.x, &t), &mut w, &mut g).expect("loss_grad");
    }
    if samples.len() >= 3 {
        let mut spans = vec![
            ("pol_priority", l.pol_priority.w),
            ("pol_target", l.pol_target.w),
            ("pol_binary", l.pol_binary.w),
            ("ln_gamma", l.ln_trunk.gamma),
            ("ln_beta", l.ln_trunk.beta),
        ];
        if cfg.cards > 0 {
            spans.push(("card_table", l.card_table));
        }
        if cfg.opts > 0 {
            spans.push(("opt_table", l.opt_table));
        }
        for (name, sp) in spans {
            let norm: f32 = g.slice(sp).iter().map(|v| v.abs()).sum();
            assert!(norm > 0.0, "{name} received zero gradient");
        }
    }
    let eval_total = |p: &Mlp3Params, w: &mut Mlp3Work| -> f32 {
        samples.iter().map(|s| forward(lv, tc, (p, None), (&s.x, &s.target()), w).expect("fwd").total(tc)).sum()
    };
    let eps = 5e-4f32;
    let (mut max_err, mut worst, mut checked, mut skipped) = (0.0f32, 0usize, 0usize, 0usize);
    for i in 0..p.data.len() {
        let orig = p.data[i];
        p.data[i] = orig + eps;
        let lp = eval_total(&p, &mut w);
        p.data[i] = orig - eps;
        let lm = eval_total(&p, &mut w);
        p.data[i] = orig;
        let (num, ana) = ((lp - lm) / (2.0 * eps), g.data[i]);
        let denom = 1.0f32.max(num.abs()).max(ana.abs());
        let rel = (num - ana).abs() / denom;
        if rel > 1e-3 {
            let l0 = eval_total(&p, &mut w);
            let one = ((lp - l0) / eps - ana).abs().min(((l0 - lm) / eps - ana).abs()) / denom;
            if one < 1e-3 {
                skipped += 1;
                continue;
            }
        }
        if rel > max_err {
            (max_err, worst) = (rel, i);
        }
        checked += 1;
    }
    assert!(checked > p.data.len() / 2, "too many kinks: {skipped}");
    assert!(max_err < 1e-3, "max rel err {max_err:.6} at param {worst} (ana={:.6})", g.data[worst]);
}

#[test]
fn gradcheck_all_tensors_tables_edges_and_three_policy_heads() {
    let cfg = small_cfg(0, 0, 16, 16);
    let samples = [
        make_rich_sample(0, 0, true, false),
        make_rich_sample(16, 28, true, true),
        make_rich_sample(80, 0, true, false),
    ];
    let tc = Mlp3TrainCfg { model: cfg, val_w: 0.35, pol_w: 1.0, val_smooth: 0.1, ..Mlp3TrainCfg::default() };
    check_grad_multi(cfg, &samples, &tc);
}

#[test]
fn gradcheck_additive_edge_shift_opt_shift_and_edge_disabled() {
    for (es, os) in [(1, 2), (EDGE_DISABLED, 0)] {
        let cfg = small_cfg(es, os, 0, 0);
        let samples = [
            make_rich_sample(0, 0, false, false),
            make_rich_sample(16, 70, false, false),
            make_rich_sample(16, 84, false, false),
        ];
        let tc = Mlp3TrainCfg { model: cfg, val_w: 0.5, pol_w: 1.0, val_smooth: 0.0, ..Mlp3TrainCfg::default() };
        check_grad_multi(cfg, &samples, &tc);
    }
}

#[test]
fn gradcheck_empty_board_and_no_winner_brier() {
    let cfg = small_cfg(0, 0, 0, 0);
    let mut s = make_rich_sample(0, 0, false, false);
    s.x.objs = 0;
    s.x.posing_obj = NO_OBJ;
    s.x.refs.fill([NO_OBJ; 3]);
    s.val = vec![0.0; 4];
    s.pol.clear();
    let tc = Mlp3TrainCfg { model: cfg, val_w: 1.0, pol_w: 1.0, val_smooth: 0.0, ..Mlp3TrainCfg::default() };
    check_grad_multi(cfg, &[s], &tc);
}

#[test]
fn adam_overfit_decreases_loss_for_float_and_qat() {
    let lv = Level::SCALAR;
    let cfg = small_cfg(0, 0, 16, 16);
    let mut samples = [
        make_rich_sample(0, 0, true, false),
        make_rich_sample(16, 28, true, false),
        make_rich_sample(80, 0, true, false),
    ];
    for s in &mut samples {
        s.val = vec![1.0, 0.0, 0.0, 0.0];
        s.pol = vec![1.0, 0.0, 0.0];
    }
    for quant in [false, true] {
        let tc = Mlp3TrainCfg { model: cfg, val_w: 0.5, pol_w: 1.0, val_smooth: 0.0, quant, ..Mlp3TrainCfg::default() };
        let mut p = Mlp3Params::init(cfg, 99).expect("init");
        let (mut g, mut w) = (Mlp3Params::zeros(cfg).expect("zeros"), Mlp3Work::default());
        let (mut m, mut v) = (vec![0.0f32; p.data.len()], vec![0.0f32; p.data.len()]);
        let (mut first, mut last) = (0.0f32, 0.0f32);
        for step in 1..=25i32 {
            g.data.fill(0.0);
            let q = quant.then(|| Mlp3Quant::new(&p).expect("quant"));
            let mut total = 0.0f32;
            for s in &samples {
                let t = s.target();
                total += loss_grad(lv, &tc, (&p, q.as_ref()), (&s.x, &t), &mut w, &mut g)
                    .expect("loss_grad")
                    .total(&tc);
            }
            assert!(total.is_finite() && g.data.iter().all(|x| x.is_finite()));
            if step == 1 {
                first = total;
            }
            last = total;
            let ac = AdamCfg {
                lr: 3e-2,
                b1: 0.9,
                b2: 0.999,
                c1: 1.0 - 0.9f32.powi(step),
                c2: 1.0 - 0.999f32.powi(step),
                eps: 1e-8,
                wd: 0.0,
            };
            adam_step(lv, &mut p.data, &g.data, &mut m, &mut v, ac).expect("adam");
        }
        assert!(last < first * 0.75, "quant={quant}: loss failed to drop ({first:.4} -> {last:.4})");
    }
}

#[test]
fn batched_loss_grad_matches_single_sample_bit_exact() {
    let (mut w, mut bw) = (Mlp3Work::default(), BatchWork::default());
    let cases = [
        (0, 0, (0, 0), 0.35, 1.0, false),
        (1, 2, (16, 16), 0.5, 1.0, false),
        (EDGE_DISABLED, 0, (16, 16), 0.25, 1.0, true),
        (0, 0, (0, 0), 0.5, 0.0, false),
        (0, 0, (0, 0), 0.0, 1.0, true),
    ];
    for lv in [Level::SCALAR, Level::detect()] {
        for (es, os, (cards, opts), val_w, pol_w, single_head) in cases {
            let cfg = small_cfg(es, os, cards, opts);
            let p = Mlp3Params::init(cfg, 123).expect("init");
            let q = Mlp3Quant::new(&p).expect("quant");
            let mut samples = if single_head {
                vec![make_rich_sample(0, 0, cfg.keyed(), false), make_rich_sample(0, 0, cfg.keyed(), true)]
            } else {
                let mut empty = make_rich_sample(80, 0, cfg.keyed(), false);
                empty.x.objs = 0;
                empty.pol.clear();
                let mut no_val = make_rich_sample(16, 70, cfg.keyed(), true);
                no_val.val.clear();
                vec![make_rich_sample(0, 0, cfg.keyed(), false), no_val, empty]
            };
            let xs: Vec<Mlp3Input> = samples.iter().map(|s| s.x.clone()).collect();
            let ts: Vec<Mlp3Target<'_>> = samples.iter().map(Sample::target).collect();
            let tc = Mlp3TrainCfg { model: cfg, val_w, pol_w, val_smooth: 0.1, ..Mlp3TrainCfg::default() };
            let (mut g_ref, mut g_b) = (Mlp3Params::zeros(cfg).unwrap(), Mlp3Params::zeros(cfg).unwrap());
            for qopt in [None, Some(&q)] {
                g_ref.data.fill(0.0);
                g_b.data.fill(0.0);
                let mut l_ref = Mlp3Loss::default();
                for (x, t) in xs.iter().zip(&ts) {
                    l_ref.add_assign(loss_grad(lv, &tc, (&p, qopt), (x, t), &mut w, &mut g_ref).unwrap());
                }
                let l_b = loss_grad_batch(lv, &tc, (&p, qopt), (&xs, &ts), &mut bw, &mut g_b).unwrap();
                assert_eq!((l_b.value.to_bits(), l_b.policy.to_bits()), (l_ref.value.to_bits(), l_ref.policy.to_bits()));
                for (idx, (&a, &b)) in g_b.data.iter().zip(&g_ref.data).enumerate() {
                    assert_eq!(a.to_bits(), b.to_bits(), "grad[{idx}] mismatch: {a} vs {b}");
                }
            }
            samples.clear();
        }
    }
}

fn make_rich_sample_136(dk_col: u8, topic_col: u8, keyed: bool, masked: bool) -> Sample {
    let mut s = make_rich_sample(dk_col, topic_col, keyed, masked);
    let mut wide = vec![0u8; s.x.objs * OBJ3_CARDLIB_DIM];
    for i in 0..s.x.objs {
        wide[i * OBJ3_CARDLIB_DIM..i * OBJ3_CARDLIB_DIM + OBJ3_DIM]
            .copy_from_slice(&s.x.feats[i * OBJ3_DIM..(i + 1) * OBJ3_DIM]);
        for j in 0..(OBJ3_CARDLIB_DIM - OBJ3_DIM) {
            wide[i * OBJ3_CARDLIB_DIM + OBJ3_DIM + j] = ((i * 29 + j * 5 + 7) % 128) as u8;
        }
    }
    s.x.feats = wide;
    s
}

#[test]
fn gradcheck_and_batched_parity_cardlib_136d_front6_and_front7() {
    for (cards, opts) in [(0u32, 0u32), (16, 16)] {
        let cfg = small_cfg(0, 0, cards, opts);
        let keyed = cfg.keyed();
        let samples = [
            make_rich_sample_136(0, 0, keyed, false),
            make_rich_sample_136(16, 28, keyed, true),
            make_rich_sample_136(80, 0, keyed, false),
        ];
        let tc = Mlp3TrainCfg {
            model: cfg,
            val_w: 0.35,
            pol_w: 1.0,
            val_smooth: 0.1,
            cardlib: true,
            ..Mlp3TrainCfg::default()
        };
        check_grad_multi(cfg, &samples, &tc);

        // Verify batched vs single-sample bit-exactness across float and QAT.
        let (mut w, mut bw) = (Mlp3Work::default(), BatchWork::default());
        let p = Mlp3Params::init_with_obj_dim(cfg, OBJ3_CARDLIB_DIM, 77).expect("init 136");
        let q = Mlp3Quant::new(&p).expect("quant 136");
        let xs: Vec<Mlp3Input> = samples.iter().map(|s| s.x.clone()).collect();
        let ts: Vec<Mlp3Target<'_>> = samples.iter().map(Sample::target).collect();
        let (mut g_ref, mut g_b) = (
            Mlp3Params::zeros_with_obj_dim(cfg, OBJ3_CARDLIB_DIM).unwrap(),
            Mlp3Params::zeros_with_obj_dim(cfg, OBJ3_CARDLIB_DIM).unwrap(),
        );
        for qopt in [None, Some(&q)] {
            g_ref.data.fill(0.0);
            g_b.data.fill(0.0);
            let mut l_ref = Mlp3Loss::default();
            for (x, t) in xs.iter().zip(&ts) {
                l_ref.add_assign(
                    loss_grad(Level::detect(), &tc, (&p, qopt), (x, t), &mut w, &mut g_ref)
                        .unwrap(),
                );
            }
            let l_b = loss_grad_batch(Level::detect(), &tc, (&p, qopt), (&xs, &ts), &mut bw, &mut g_b)
                .unwrap();
            assert_eq!(
                (l_b.value.to_bits(), l_b.policy.to_bits()),
                (l_ref.value.to_bits(), l_ref.policy.to_bits())
            );
            for (idx, (&a, &b)) in g_b.data.iter().zip(&g_ref.data).enumerate() {
                assert_eq!(a.to_bits(), b.to_bits(), "136D grad[{idx}] mismatch");
            }
            // Confirm cardlib columns (72..136) received non-zero gradients.
            let cardlib_grad: f32 = g_b
                .dense(p.layout.obj_in)
                .0
                .as_chunks::<OBJ3_CARDLIB_DIM>()
                .0
                .iter()
                .flat_map(|row| &row[OBJ3_DIM..])
                .map(|v| v.abs())
                .sum();
            assert!(cardlib_grad > 0.0, "136D cardlib columns received zero gradient");
        }
    }
}
