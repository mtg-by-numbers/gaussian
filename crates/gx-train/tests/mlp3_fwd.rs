//! Tests for `gx_train::mlp3` float and exact-integer QAT forward passes.

gx_alloc::install!();

use core::f64::consts::LN_2;

use std::sync::Arc;

use gx_encode::facts::{CARDLIB_DIM, CardFacts, CardLib};
use gx_encode::rows::v3::{OBJ3_CARDLIB_DIM, OBJ3_DIM};
use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_infer::kit::fixed;
use gx_infer::mlp3::{Cfg, EDGE_DISABLED, FRONT_CARDLIB, FRONT_KEYED_CARDLIB, Mlp3, read_layers};
use gx_infer::model::{Model, Out, POT, Scratch};
use gx_simd::Level;
use gx_train::mlp3::{
    BatchWork, EncodeOpts, Mlp3Input, Mlp3Loss, Mlp3Params, Mlp3Quant, Mlp3Target, Mlp3TrainCfg,
    Mlp3Work, export_gxnet2, forward, forward_batch, load,
};

fn init_cfg(edge_shift: u8, opt_shift: u8, (cards, opts): (u32, u32), seed: u64) -> Mlp3Params {
    let cfg = Cfg { d_obj: 8, d_hid: 16, d_opt: 8, d_pol: 8, pool_shift: 2, edge_shift, ctx_shift: 2, opt_shift, cards, opts };
    let mut p = Mlp3Params::init(cfg, seed).expect("init");
    let l = p.layout;
    for (sp, mul, md) in [(l.card_table, 37, 19), (l.opt_table, 29, 17)] {
        for (i, v) in p.slice_mut(sp).iter_mut().enumerate() {
            *v = (((i * mul) % md) as f32 - (md / 2) as f32) * 0.04;
        }
    }
    p
}

#[test]
fn qat_forward_matches_infer_across_modes_and_tables() {
    let q16_to_nat = (LN_2 / 65_536.0) as f32;
    let mut w = Mlp3Work::default();
    let cases = [
        (0, 0, (0, 0), true, 11),
        (0, 0, (0, 0), false, 12),
        (2, 2, (0, 0), true, 13),
        (EDGE_DISABLED, 0, (0, 0), true, 14),
        (0, 0, (64, 64), false, 15),
        (EDGE_DISABLED, 1, (64, 64), false, 16),
    ];
    for (es, os, tbl, without_facts, seed) in cases {
        let p = init_cfg(es, os, tbl, seed);
        let (cfg, q) = (p.layout.cfg, Mlp3Quant::new(&p).expect("quant"));
        let bytes = export_gxnet2(&p, "mlp3-fwd-test", 4, without_facts).expect("export");
        let model = load(&bytes, Level::SCALAR).expect("load");
        let info = model.info();
        let (mut sc, mut cells) = (Scratch::new(info), vec![0i32; info.out_cells()]);
        let tc = Mlp3TrainCfg { model: cfg, without_facts, quant: true, ..Mlp3TrainCfg::default() };
        for sample in 0..4 {
            let owned = fixed(cfg.schema(), sample);
            let obs = owned.obs();
            cells.fill(0);
            model.eval(&obs, info.all(), &mut sc, &mut Out { cells: &mut cells }).expect("infer");
            let x = Mlp3Input::new(&obs, 4, None, cfg.keyed()).expect("input");
            let t = Mlp3Target::default();
            let loss = forward(Level::SCALAR, &tc, (&p, Some(&q)), (&x, &t), &mut w).expect("qat");
            assert_eq!(loss, Mlp3Loss::default());
            for (r, (&pq, &cell)) in w.val_probs.iter().zip(&cells[info.offset(0)..][..x.seats]).enumerate() {
                let pi = cell as f32 / POT as f32;
                assert!((pq - pi).abs() < 2e-3, "sample {sample} seat {r}: qat={pq} infer={pi}");
            }
            for (j, (&lq, &cell)) in w.pol_logits.iter().zip(&cells[info.offset(1)..][..x.opts]).enumerate() {
                let li = cell as f32 * q16_to_nat;
                assert!((lq - li).abs() < 2e-4, "sample {sample} opt {j}: qat={lq} infer={li}");
            }
        }
    }
}

#[test]
fn float_forward_losses_masking_and_empty_board() {
    let p = init_cfg(0, 0, (64, 64), 77);
    let tc = Mlp3TrainCfg { model: p.layout.cfg, val_w: 0.5, pol_w: 1.0, val_smooth: 0.1, ..Mlp3TrainCfg::default() };
    let owned = fixed(&ROWS_4, 0);
    let mut x = Mlp3Input::new(&owned.obs(), 4, None, true).expect("input");
    let mut w = Mlp3Work::default();
    let (vt, pt, mut mask) = ([0.5, 0.25, 0.15, 0.10], vec![0.6; x.opts], vec![true; x.opts]);
    if x.opts > 1 {
        mask[x.opts - 1] = false;
    }
    let t = Mlp3Target { value: &vt[..x.seats], policy: &pt, policy_mask: &mask };
    let l1 = forward(Level::SCALAR, &tc, (&p, None), (&x, &t), &mut w).expect("float fwd");
    assert!(l1.value.is_finite() && l1.value > 0.0 && l1.policy.is_finite() && l1.policy > 0.0);
    assert!(l1.total(&tc).is_finite() && (x.opts <= 1 || w.pol_probs[x.opts - 1] == 0.0));
    x.objs = 0;
    let z = vec![0.0; x.seats];
    let t0 = Mlp3Target { value: &z, policy: &[], policy_mask: &[] };
    let l0 = forward(Level::SCALAR, &tc, (&p, None), (&x, &t0), &mut w).expect("empty board");
    assert!(l0.value.is_finite() && l0.value > 0.0 && l0.policy == 0.0);
}

#[test]
fn forward_batch_matches_forward_bit_exact_across_modes_and_heads() {
    let (mut w, mut bw, vt) = (Mlp3Work::default(), BatchWork::default(), [0.5f32, 0.25, 0.15, 0.10]);
    for (es, os, tbl, seed) in [(0, 0, (0, 0), 21), (2, 2, (64, 64), 22), (EDGE_DISABLED, 0, (64, 64), 23)] {
        let p = init_cfg(es, os, tbl, seed);
        let (cfg, q) = (p.layout.cfg, Mlp3Quant::new(&p).expect("quant"));
        let tc = Mlp3TrainCfg { model: cfg, val_smooth: 0.1, ..Mlp3TrainCfg::default() };
        let mut xs: Vec<_> = (0..4)
            .map(|s| Mlp3Input::new(&fixed(cfg.schema(), s).obs(), 4, None, cfg.keyed()).unwrap())
            .collect();
        xs[3].objs = 0;
        let pts: Vec<_> = xs.iter().map(|x| vec![1.0 / x.opts.max(1) as f32; x.opts]).collect();
        let mut mks: Vec<_> = xs.iter().map(|x| vec![true; x.opts]).collect();
        if xs[1].opts > 1 { mks[1][xs[1].opts - 1] = false; }
        let ts: Vec<_> = (0..4)
            .map(|i| if i == 2 { Mlp3Target::default() } else { Mlp3Target { value: &vt[..xs[i].seats], policy: &pts[i], policy_mask: &mks[i] } })
            .collect();
        for qopt in [None, Some(&q)] {
            forward_batch(Level::SCALAR, &tc, (&p, qopt), (&xs, &ts), &mut bw).expect("batch");
            for (i, (x, t)) in xs.iter().zip(&ts).enumerate() {
                let l_ref = forward(Level::SCALAR, &tc, (&p, qopt), (x, t), &mut w).expect("ref");
                let (l_b, vp_b, pl_b) = bw.sample_out(i);
                assert_eq!((l_b.value.to_bits(), l_b.policy.to_bits()), (l_ref.value.to_bits(), l_ref.policy.to_bits()));
                assert!(vp_b.len() == w.val_probs.len() && vp_b.iter().zip(&w.val_probs).all(|(a, b)| a.to_bits() == b.to_bits()));
                assert!(pl_b.len() == w.pol_logits.len() && pl_b.iter().zip(&w.pol_logits).all(|(a, b)| a.to_bits() == b.to_bits()));
            }
        }
    }
}

#[test]
fn qat_forward_matches_infer_for_front6_and_front7_with_cardlib() {
    let q16_to_nat = (LN_2 / 65_536.0) as f32;
    let mut w = Mlp3Work::default();
    let reg = gx_encode::Registry::builtin();

    // Build a CardLib with entries for keys 1..=20 so both ROWS_2 (ids) and ROWS_4 (keys) hit.
    let mut gxcl = Vec::with_capacity(24 + 20 * (4 + CARDLIB_DIM));
    gxcl.extend_from_slice(b"GXCL");
    gxcl.extend_from_slice(&1u32.to_le_bytes());
    gxcl.extend_from_slice(&(CARDLIB_DIM as u32).to_le_bytes());
    gxcl.extend_from_slice(&20u32.to_le_bytes());
    gxcl.extend_from_slice(&0x55aa_1234_u64.to_le_bytes());
    for k in 1i32..=20 {
        gxcl.extend_from_slice(&k.to_le_bytes());
        let mut v = [0u8; CARDLIB_DIM];
        for (j, b) in v.iter_mut().enumerate() {
            *b = ((k as usize * 13 + j * 3 + 5) % 128) as u8;
        }
        gxcl.extend_from_slice(&v);
    }
    let lib = Arc::new(CardLib::parse(&gxcl).expect("parse GXCL"));
    let book = gx_bench::prog::Book::new().expect("book");
    let keys: Vec<i32> = (1..=20).collect();
    let facts = Arc::new(
        CardFacts::build(&book, 20)
            .with_keys(&keys)
            .expect("keys")
            .with_cardlib_shared(lib),
    );

    for (cards, opts, want_front, schema) in [
        (0u32, 0u32, FRONT_CARDLIB, &ROWS_2),
        (64, 64, FRONT_KEYED_CARDLIB, &ROWS_4),
    ] {
        let cfg = Cfg {
            d_obj: 8,
            d_hid: 16,
            d_opt: 8,
            d_pol: 8,
            pool_shift: 2,
            edge_shift: 0,
            ctx_shift: 2,
            opt_shift: 0,
            cards,
            opts,
        };
        let mut p = Mlp3Params::init_with_obj_dim(cfg, OBJ3_CARDLIB_DIM, 31 + u64::from(want_front))
            .expect("init 136");
        let l = p.layout;
        for (sp, mul, md) in [(l.card_table, 37, 19), (l.opt_table, 29, 17)] {
            for (i, v) in p.slice_mut(sp).iter_mut().enumerate() {
                *v = (((i * mul) % md) as f32 - (md / 2) as f32) * 0.04;
            }
        }
        let q = Mlp3Quant::new(&p).expect("quant");
        let bytes = export_gxnet2(&p, "mlp3-cardlib-fwd", 4, false).expect("export");
        let (nf, sc_schema) = gx_infer::file::read(&bytes, &reg).expect("read");
        assert_eq!(nf.info.front, want_front);
        let (layers, val_h, pol_h) = read_layers(&nf, sc_schema).expect("layers");
        let model = Mlp3::new(nf.info, layers, val_h, pol_h, Level::SCALAR)
            .with_facts(Arc::clone(&facts));
        let info = model.info();
        let (mut sc, mut cells) = (Scratch::new(info), vec![0i32; info.out_cells()]);
        let tc = Mlp3TrainCfg {
            model: cfg,
            quant: true,
            cardlib: true,
            ..Mlp3TrainCfg::default()
        };
        let enc_opts = EncodeOpts {
            table_keyed: cfg.keyed(),
            cardlib: true,
            obs_keyed: cfg.keyed(),
            use_facts: true,
        };
        for sample in 0..4u8 {
            let mut owned = fixed(schema, sample);
            // Set known flag + valid key/id in 1..=20 so cardlib lanes are active.
            let (oo, ow) = (schema.offset(2), schema.blocks[2].width());
            for i in 0..usize::from(owned.rows[2]) {
                owned.cells[oo + i * ow + 2] = (i as i32 % 20) + 1;
                owned.cells[oo + i * ow + 3] = 1;
            }
            let obs = owned.obs();
            cells.fill(0);
            model
                .eval(&obs, info.all(), &mut sc, &mut Out { cells: &mut cells })
                .expect("infer");
            let x = Mlp3Input::new_opts(&obs, 4, Some(&facts), enc_opts).expect("input");
            if x.objs > 0 {
                assert!(
                    x.feats[48..66].iter().any(|&b| b != 0),
                    "front={want_front}: expected non-zero FaceFacts"
                );
                assert!(
                    x.feats[OBJ3_DIM..OBJ3_CARDLIB_DIM].iter().any(|&b| b != 0),
                    "front={want_front}: expected non-zero CardLib tail"
                );
            }
            let t = Mlp3Target::default();
            let loss = forward(Level::SCALAR, &tc, (&p, Some(&q)), (&x, &t), &mut w).expect("qat");
            assert_eq!(loss, Mlp3Loss::default());
            for (r, (&pq, &cell)) in w
                .val_probs
                .iter()
                .zip(&cells[info.offset(0)..][..x.seats])
                .enumerate()
            {
                let pi = cell as f32 / POT as f32;
                assert!(
                    (pq - pi).abs() < 2e-3,
                    "front={want_front} sample {sample} seat {r}: qat={pq} infer={pi}"
                );
            }
            for (j, (&lq, &cell)) in w
                .pol_logits
                .iter()
                .zip(&cells[info.offset(1)..][..x.opts])
                .enumerate()
            {
                let li = cell as f32 * q16_to_nat;
                assert!(
                    (lq - li).abs() < 2e-4,
                    "front={want_front} sample {sample} opt {j}: qat={lq} infer={li}"
                );
            }
        }
    }
}
