//! Round-trip quantization, `gxnet/2` export (`GOLD` digests + `gx_infer::kit::check`),
//! checkpointing, and `zero_rows2_untrained` masking tests for `gx-train::mlp3`.

gx_alloc::install!();

use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_infer::kit::check;
use gx_infer::mlp3::{Cfg, EDGE_DISABLED, FRONT, FRONT_KEYED, FRONT_NO_FACTS, MAJOR, NAME};
use gx_simd::Level;
use gx_train::mlp3::{Mlp3Params, Mlp3Quant, export_gxnet2, load};

const SM: Cfg = Cfg { d_obj: 16, d_hid: 32, d_opt: 16, d_pol: 16, ..Cfg::DEFAULT };

#[test]
fn export_round_trips_and_passes_kit_across_modes_and_levels() {
    let cases = [
        (SM, false, FRONT, &ROWS_2),
        (SM, true, FRONT_NO_FACTS, &ROWS_2),
        (Cfg { cards: 64, opts: 64, ..SM }, false, FRONT_KEYED, &ROWS_4),
        (Cfg { edge_shift: EDGE_DISABLED, ..SM }, false, FRONT, &ROWS_2),
    ];
    for (idx, (cfg, without_facts, want_front, schema)) in cases.into_iter().enumerate() {
        let mut p = Mlp3Params::init(cfg, 10 + idx as u64).expect("init");
        if cfg.keyed() {
            for (i, v) in p.slice_mut(p.layout.card_table).iter_mut().enumerate() {
                *v = ((i % 13) as f32 - 6.0) * 0.03;
            }
            for (i, v) in p.slice_mut(p.layout.opt_table).iter_mut().enumerate() {
                *v = ((i % 11) as f32 - 5.0) * 0.02;
            }
            // Exercise Table::HEADROOM bias clamping on table-fed layers.
            p.dense_mut(p.layout.obj_in).1[0] = 1e6;
            p.dense_mut(p.layout.opt_enc).1[0] = -1e6;
        }
        let bytes = export_gxnet2(&p, "mlp3-test", 4, without_facts).expect("export");
        for lv in Level::detect().available() {
            let m = load(&bytes, lv).expect("load");
            let info = m.info();
            assert_eq!((info.arch.as_str(), info.major), (NAME, MAJOR));
            assert_eq!((info.front, info.encoder.as_str()), (want_front, schema.name));
            assert!(info.gold.is_some());
            assert!(check(m.as_ref(), schema, &[]).expect("kit").gold, "case {idx} {}", lv.name());
        }
    }
}

#[test]
fn zero_rows2_untrained_masks_live_only_and_fact_columns() {
    let mut with_facts = Mlp3Params::init(SM, 7).expect("init");
    let before = with_facts.clone();
    with_facts.zero_rows2_untrained(false);
    let l = with_facts.layout;
    assert_eq!(with_facts.dense(l.obj_in).0, before.dense(l.obj_in).0);
    for row in with_facts.dense(l.seat_enc).0.chunks_exact(l.seat_enc.k) {
        assert!((row[28] == 0.0) && (row[27] != 0.0));
    }
    let pos_lo = 32 + 3 * SM.d_obj;
    for row in with_facts.dense(l.opt_enc).0.chunks_exact(l.opt_enc.k) {
        assert!(row[pos_lo..pos_lo + SM.d_obj].iter().all(|&v| v == 0.0) && row[23] != 0.0);
    }
    for (cfg, without_facts) in [(SM, true), (Cfg { cards: 16, opts: 16, ..SM }, false)] {
        let mut p = Mlp3Params::init(cfg, 9).expect("init");
        p.zero_rows2_untrained(without_facts);
        let l = p.layout;
        for row in p.dense(l.obj_in).0.chunks_exact(l.obj_in.k) {
            assert!(row[48..66].iter().all(|&v| v == 0.0) && row[47] != 0.0);
        }
        for row in p.dense(l.opt_enc).0.chunks_exact(l.opt_enc.k) {
            assert!([23usize, 26, 27, 28, 29].iter().all(|&c| row[c] == 0.0));
            assert!(row[pos_lo..pos_lo + cfg.d_obj].iter().all(|&v| v == 0.0));
        }
    }
}

#[test]
fn checkpoint_digest_and_quant_deq_stay_consistent() {
    let cfg = Cfg { cards: 32, opts: 16, ..SM };
    let a = Mlp3Params::init(cfg, 42).expect("init a");
    let b = Mlp3Params::init(cfg, 42).expect("init b");
    assert_eq!(a.digest(), b.digest());
    assert!(a.slice(a.layout.card_table).iter().all(|&v| v == 0.0));
    assert!(a.slice(a.layout.opt_table).iter().all(|&v| v == 0.0));
    let raw = a.save_checkpoint();
    let loaded = Mlp3Params::load_checkpoint(&raw).expect("load ckpt");
    assert_eq!((loaded.digest(), loaded.layout), (a.digest(), a.layout));
    assert!(Mlp3Params::load_checkpoint(&raw[..40]).is_err());
    let q = Mlp3Quant::new(&a).expect("quant");
    let (w_src, w_deq) = (a.dense(a.layout.obj_in).0, q.deq.dense(a.layout.obj_in).0);
    let err = w_src.iter().zip(w_deq).fold(0.0f64, |m, (&x, &y)| m.max((f64::from(x) - f64::from(y)).abs()));
    assert!(err <= 0.501 * q.obj_in.scale, "err={err}");
}
