//! Unit tests for `mlp/3` front 6/7 (`CardFacts` + 64D `GXCL` `CardLib`).

use gx_encode::Registry;
use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_simd::Level;

use crate::file::{Archs, LoadError, load as load_file, read};
use crate::kit::check;
use crate::mlp3::tests::{SM, edit, eval_one, load, load_mlp3, mk_cfg, rich_obs};
use crate::mlp3::{
    EDGE_DISABLED, FRONT, FRONT_CARDLIB, FRONT_KEYED, FRONT_KEYED_CARDLIB, read_layers,
    scratch_bytes, scratch_bytes_for, test_net, test_net_front,
};
use crate::model::{Model, ModelInfo, Out, POT, Scratch};

#[test]
fn front_cardlib_6_and_7_round_trip_reject_bad_shapes_and_share_scratch() {
    use gx_encode::rows::v3::{OBJ3_CARDLIB_DIM, OBJ3_DIM};

    let reg = Registry::builtin();
    let cfg_u = SM;
    let cfg_k = mk_cfg(64, 64, 0, 0);

    // Front 3/4/5 scratch size is completely unchanged (72B object width).
    let m3 = load_mlp3(&test_net(51, cfg_u, 4, None), Level::SCALAR);
    assert_eq!(m3.info().scratch_bytes as usize, scratch_bytes(&cfg_u));
    assert_eq!(
        m3.info().scratch_bytes as usize,
        scratch_bytes_for(&cfg_u, OBJ3_DIM)
    );

    // Front 6 (unkeyed ROWS_2, 136B) and Front 7 (keyed ROWS_4, 136B) round-trip.
    let b6 = test_net_front(61, cfg_u, FRONT_CARDLIB, 4, None);
    let b7 = test_net_front(71, cfg_k, FRONT_KEYED_CARDLIB, 4, None);
    let (n6, s6) = read(&b6, &reg).expect("read front 6");
    let (l6, _, _) = read_layers(&n6, s6).expect("layers front 6");
    assert_eq!(
        (n6.info.front, s6.name, l6.obj_in.k),
        (FRONT_CARDLIB, ROWS_2.name, OBJ3_CARDLIB_DIM)
    );
    let (n7, s7) = read(&b7, &reg).expect("read front 7");
    let (l7, _, _) = read_layers(&n7, s7).expect("layers front 7");
    assert_eq!(
        (n7.info.front, s7.name, l7.obj_in.k),
        (FRONT_KEYED_CARDLIB, ROWS_4.name, OBJ3_CARDLIB_DIM)
    );

    let m6 = load_mlp3(&b6, Level::detect());
    let m7 = load_mlp3(&b7, Level::detect());
    assert_eq!(
        m6.info().scratch_bytes as usize,
        scratch_bytes_for(&cfg_u, OBJ3_CARDLIB_DIM)
    );
    assert_eq!(
        m7.info().scratch_bytes as usize,
        scratch_bytes_for(&cfg_k, OBJ3_CARDLIB_DIM)
    );
    assert!(m6.info().scratch_bytes > m3.info().scratch_bytes);

    // Reject mismatched front/keyed/width combinations.
    let hdr = |b: &[u8], f: &dyn Fn(&mut ModelInfo)| load(&edit(b, f, |_| {})).err();
    assert!(matches!(
        hdr(&b6, &|i| i.front = FRONT_KEYED_CARDLIB),
        Some(LoadError::Front { .. })
    ));
    assert!(matches!(
        hdr(&b7, &|i| i.front = FRONT_CARDLIB),
        Some(LoadError::Front { .. })
    ));
    assert!(matches!(
        hdr(&b6, &|i| i.front = FRONT),
        Some(LoadError::Shape(_))
    ));
    assert!(matches!(
        hdr(&b7, &|i| i.front = FRONT_KEYED),
        Some(LoadError::Shape(_))
    ));
    let b3 = test_net(51, cfg_u, 4, None);
    let b4 = test_net(52, cfg_k, 4, None);
    assert!(matches!(
        hdr(&b3, &|i| i.front = FRONT_CARDLIB),
        Some(LoadError::Shape(_))
    ));
    assert!(matches!(
        hdr(&b4, &|i| i.front = FRONT_KEYED_CARDLIB),
        Some(LoadError::Shape(_))
    ));

    // Shared Scratch across front=3 (72B), front=6 (136B), front=7 (136B) matches own Scratch.
    let x2 = rich_obs(&ROWS_2, 4, 0, 0, true);
    let x4 = rich_obs(&ROWS_4, 4, 1, 2, true);
    let mut shared = Scratch::default();
    for (m, x) in [(&m3, &x2), (&m6, &x2), (&m7, &x4), (&m3, &x2), (&m6, &x2)] {
        shared.fit(m.info());
        let mut own = Scratch::new(m.info());
        let (mut got, mut want) = (vec![0; m.info().out_cells()], vec![0; m.info().out_cells()]);
        m.eval(
            &x.obs(),
            m.info().all(),
            &mut shared,
            &mut Out { cells: &mut got },
        )
        .expect("shared");
        m.eval(
            &x.obs(),
            m.info().all(),
            &mut own,
            &mut Out { cells: &mut want },
        )
        .expect("own");
        assert_eq!(
            got,
            want,
            "shared scratch mismatch for front={}",
            m.info().front
        );
    }
}

#[test]
fn front_cardlib_6_and_7_pass_kit_simd_and_objcache_parity() {
    let reg = Registry::builtin();
    let levels: Vec<Level> = Level::detect().available().collect();
    for (cfg, front, schema) in [
        (SM, FRONT_CARDLIB, &ROWS_2),
        (mk_cfg(64, 64, 0, 0), FRONT_KEYED_CARDLIB, &ROWS_4),
        (
            mk_cfg(64, 0, EDGE_DISABLED, 2),
            FRONT_KEYED_CARDLIB,
            &ROWS_4,
        ),
    ] {
        let bytes = test_net_front(83 + u64::from(front), cfg, front, 4, None);
        let m_fast = load_file(&bytes, &reg, &Archs::for_level(Level::detect())).expect("load");
        assert!(
            check(m_fast.as_ref(), schema, &[]).is_ok(),
            "front={front} failed kit"
        );

        let sc = load_mlp3(&bytes, Level::SCALAR);
        let x = rich_obs(schema, 4, 1, 2, true);
        let want = eval_one(&sc, &x, 2);
        assert_eq!(want[..4].iter().sum::<i32>(), POT);

        for &lv in &levels {
            let m = load_mlp3(&bytes, lv);
            let mut s = Scratch::new(m.info());
            let (mut cold, mut warm) =
                (vec![0; m.info().out_cells()], vec![0; m.info().out_cells()]);
            m.eval_obs(
                &x.obs(),
                2,
                m.info().all(),
                &mut s,
                &mut Out { cells: &mut cold },
            )
            .expect("cold");
            let (_, misses1) = s.cache_stats();
            assert!(misses1 > 0, "expected cache misses on cold call");
            m.eval_obs(
                &x.obs(),
                2,
                m.info().all(),
                &mut s,
                &mut Out { cells: &mut warm },
            )
            .expect("warm");
            let (hits2, misses2) = s.cache_stats();
            assert!(
                hits2 > 0 && misses2 == misses1,
                "expected pure cache hits on warm call"
            );
            assert_eq!(cold, want, "front={front} {} cold != scalar", lv.name());
            assert_eq!(warm, want, "front={front} {} warm != scalar", lv.name());
        }
    }
}
