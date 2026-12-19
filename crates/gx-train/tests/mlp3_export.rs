//! Round-trip quantization, `gxnet/2` export (`GOLD` digests + `gx_infer::kit::check`),
//! checkpointing, and `zero_rows2_untrained` masking tests for `gx-train::mlp3`.

gx_alloc::install!();

use gx_encode::rows::v3::{OBJ3_CARDLIB_DIM, OBJ3_DIM};
use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_infer::kit::check;
use gx_infer::mlp3::{
    Cfg, EDGE_DISABLED, FRONT, FRONT_CARDLIB, FRONT_KEYED, FRONT_KEYED_CARDLIB, FRONT_NO_FACTS,
    MAJOR, NAME,
};
use gx_simd::Level;
use gx_train::mlp3::{Mlp3Params, Mlp3Quant, export_gxnet2, load};

const SM: Cfg = Cfg { d_obj: 16, d_hid: 32, d_opt: 16, d_pol: 16, ..Cfg::DEFAULT };

#[test]
fn export_round_trips_and_passes_kit_across_modes_and_levels() {
    let cases = [
        (SM, OBJ3_DIM, false, FRONT, &ROWS_2),
        (SM, OBJ3_DIM, true, FRONT_NO_FACTS, &ROWS_2),
        (Cfg { cards: 64, opts: 64, ..SM }, OBJ3_DIM, false, FRONT_KEYED, &ROWS_4),
        (Cfg { edge_shift: EDGE_DISABLED, ..SM }, OBJ3_DIM, false, FRONT, &ROWS_2),
        (SM, OBJ3_CARDLIB_DIM, false, FRONT_CARDLIB, &ROWS_2),
        (
            Cfg { cards: 64, opts: 64, ..SM },
            OBJ3_CARDLIB_DIM,
            false,
            FRONT_KEYED_CARDLIB,
            &ROWS_4,
        ),
    ];
    for (idx, (cfg, obj_dim, without_facts, want_front, schema)) in cases.into_iter().enumerate() {
        let mut p = Mlp3Params::init_with_obj_dim(cfg, obj_dim, 10 + idx as u64).expect("init");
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
    // FRONT_KEYED_CARDLIB (136D keyed): keeps FaceFacts (48..66) and CardLib (72..136) when without_facts=false.
    let cfg_k = Cfg { cards: 16, opts: 16, ..SM };
    let mut p7 = Mlp3Params::init_with_obj_dim(cfg_k, OBJ3_CARDLIB_DIM, 11).expect("init 136");
    let before7 = p7.clone();
    p7.zero_rows2_untrained(false);
    assert_eq!(p7.dense(p7.layout.obj_in).0, before7.dense(p7.layout.obj_in).0);
    // When without_facts=true on 136D, masks 48..66 while leaving 72..136 intact.
    p7.zero_rows2_untrained(true);
    for row in p7.dense(p7.layout.obj_in).0.as_chunks::<OBJ3_CARDLIB_DIM>().0 {
        assert!(row[48..66].iter().all(|&v| v == 0.0));
        assert!(row[OBJ3_DIM..OBJ3_CARDLIB_DIM].iter().any(|&v| v != 0.0));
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

    // 136D checkpoint round-trip.
    let a136 = Mlp3Params::init_with_obj_dim(cfg, OBJ3_CARDLIB_DIM, 43).expect("init 136");
    let raw136 = a136.save_checkpoint();
    let loaded136 = Mlp3Params::load_checkpoint(&raw136).expect("load 136 ckpt");
    assert_eq!((loaded136.digest(), loaded136.layout, loaded136.obj_dim()), (a136.digest(), a136.layout, OBJ3_CARDLIB_DIM));
}

#[test]
fn checkpoint_v2_meta_and_cardlib_loader_reject_mismatches() {
    use gx_encode::facts::{CARDLIB_DIM, CardFacts, CardLib};
    use gx_train::mlp3::cli::{load_init, load_model_with_facts};
    use gx_train::mlp3::{Mlp3CkptMeta, export_gxnet2};
    use std::sync::Arc;

    let cfg = Cfg { cards: 0, opts: 0, ..SM };
    let p = Mlp3Params::init_with_obj_dim(cfg, OBJ3_CARDLIB_DIM, 55).expect("init");
    let meta = Mlp3CkptMeta {
        front: FRONT_CARDLIB,
        obj_dim: OBJ3_CARDLIB_DIM as u32,
        without_facts: false,
        cardlib_hash: 0xdead_beef_cafe_1234,
    };
    let v2 = p.save_checkpoint_v2(meta);
    let (loaded, got_meta) = Mlp3Params::load_checkpoint_with_meta(&v2).expect("load v2");
    assert_eq!(loaded.digest(), p.digest());
    assert_eq!(got_meta, Some(meta));

    // Legacy v1 header still loads with meta = None.
    let mut v1 = Vec::with_capacity(48 + p.data.len() * 4);
    v1.extend_from_slice(b"gxm3\x01\x00\x00\x00");
    v1.extend_from_slice(&cfg.to_bytes());
    v1.extend(p.data.iter().flat_map(|v| v.to_le_bytes()));
    let (lv1, mv1) = Mlp3Params::load_checkpoint_with_meta(&v1).expect("load v1");
    assert_eq!((lv1.digest(), mv1), (p.digest(), None));

    // load_init enforces exact front / without_facts / cardlib_hash match on v2.
    let ck_path = std::env::temp_dir().join(format!("gx_ckpt_v2_{}.gxm3", std::process::id()));
    std::fs::write(&ck_path, &v2).unwrap();
    assert!(load_init(Some(&ck_path), cfg, meta, 1).is_ok());
    assert!(
        load_init(
            Some(&ck_path),
            cfg,
            Mlp3CkptMeta { cardlib_hash: 0x9999, ..meta },
            1,
        )
        .is_err()
    );
    assert!(
        load_init(
            Some(&ck_path),
            cfg,
            Mlp3CkptMeta { without_facts: true, ..meta },
            1,
        )
        .is_err()
    );
    let _ = std::fs::remove_file(&ck_path);

    // load_model_with_facts refuses front=6/7 without CardLib (when GX_CARDLIB unset).
    let net6 = export_gxnet2(&p, "f6-req", 2, false).expect("export f6");
    if std::env::var_os("GX_CARDLIB").is_none() {
        let err = load_model_with_facts(&net6, Level::SCALAR, None)
            .err()
            .expect("missing CardLib must fail");
        assert!(err.contains("CardLib"), "unexpected err: {err}");
    }
    let mut gxcl = Vec::with_capacity(24);
    gxcl.extend_from_slice(b"GXCL");
    gxcl.extend_from_slice(&1u32.to_le_bytes());
    gxcl.extend_from_slice(&(CARDLIB_DIM as u32).to_le_bytes());
    gxcl.extend_from_slice(&0u32.to_le_bytes());
    gxcl.extend_from_slice(&0x1234_5678u64.to_le_bytes());
    let lib = Arc::new(CardLib::parse(&gxcl).unwrap());
    let loaded_m = load_model_with_facts(
        &net6,
        Level::SCALAR,
        Some(Arc::new(CardFacts::from_cardlib(lib))),
    )
    .expect("front=6 with CardLib loads");
    assert_eq!(loaded_m.info().front, FRONT_CARDLIB);
}
