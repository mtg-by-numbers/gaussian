//! Unit tests for `mlp/3` front 6/7 (`CardFacts` + 64D `GXCL` `CardLib`).

use gx_encode::Registry;
use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_simd::Level;

use crate::file::{Archs, LoadError, load as load_file, read};
use crate::kit::{Owned, check};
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

#[test]
fn front_cardlib_6_and_7_eval_view_matches_eval_bit_exact_with_facts_and_cache() {
    use std::sync::Arc;

    use gx_core::control::{Decision, DecisionKind, Topic};
    use gx_core::legal::class;
    use gx_encode::facts::{CARDLIB_DIM, CardFacts, CardLib};
    use gx_encode::rows::{OPTION2_W, Rows2, Rows4};
    use gx_encode::view::{Board, Pending, SeatView};
    use gx_encode::{Out as EncOut, SeatEncoder};
    use gx_state::event::{Event, emit};
    use gx_state::journal::NoJournal;
    use gx_state::store::n4;
    use gx_state::zone::{self, Cause, Pos, pack_dest};
    use gx_view::ce::part::{Face, Program};
    use gx_view::chars::kw;
    use gx_view::derive::Buffer as _;

    struct SmallProg([Face; 5]);
    impl Program for SmallProg {
        fn face(&self, card: u16, _face: u8) -> Face {
            self.0.get(usize::from(card)).copied().unwrap_or_default()
        }
    }
    let mut faces = [Face::default(); 5];
    // Creature, Instant, Land, Enchantment with distinct printed stats and keywords.
    faces[1].types = 1 << 3; // Creature
    faces[1].mana_value = 3;
    faces[1].power = 4;
    faces[1].toughness = 3;
    faces[1].keywords = kw::FLYING | kw::HEXPROOF;
    faces[2].types = 1 << 6; // Instant
    faces[2].mana_value = 2;
    faces[2].keywords = kw::FLASH;
    faces[3].types = 1 << 8; // Land
    faces[4].types = 1 << 5; // Enchantment
    faces[4].mana_value = 1;
    let prog = SmallProg(faces);

    // Build GXCL v1 CardLib with distinct non-zero 64D vectors for cards 1..=4.
    let keys = [41_001i32, 12_002, 79_003, 55_004];
    let mut entries: Vec<(i32, [u8; CARDLIB_DIM])> = keys
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            let mut v = [0u8; CARDLIB_DIM];
            for (j, b) in v.iter_mut().enumerate() {
                *b = ((i * 23 + j * 7 + 11) % 128) as u8;
            }
            (k, v)
        })
        .collect();
    entries.sort_by_key(|&(k, _)| k);
    let mut gxcl = Vec::with_capacity(24 + entries.len() * (4 + CARDLIB_DIM));
    gxcl.extend_from_slice(b"GXCL");
    gxcl.extend_from_slice(&1u32.to_le_bytes());
    gxcl.extend_from_slice(&(CARDLIB_DIM as u32).to_le_bytes());
    gxcl.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    gxcl.extend_from_slice(&0x9988_7766_5544_3322u64.to_le_bytes());
    for &(ck, ref v) in &entries {
        gxcl.extend_from_slice(&ck.to_le_bytes());
        gxcl.extend_from_slice(v);
    }
    let lib = CardLib::parse(&gxcl).expect("parse GXCL");
    let facts = Arc::new(
        CardFacts::build(&prog, 4)
            .with_keys(&keys)
            .expect("keys")
            .with_cardlib(&lib),
    );

    let mut store = Box::new(n4::Store::EMPTY);
    let mut derived = Box::new(n4::Derived::ZERO);
    let bf = zone::battlefield(4);
    let hand0 = zone::hand(0);
    for (slot, dest, card) in [
        (0u32, pack_dest(bf, Pos::Bottom), 1u32),
        (1, pack_dest(bf, Pos::Bottom), 3),
        (2, pack_dest(hand0, Pos::Bottom), 2),
        (3, pack_dest(bf, Pos::Bottom), 4),
    ] {
        let ev = Event::zone_move(0, slot, dest, Cause::Create).with_b(card);
        assert!(
            emit::<NoJournal, (), n4::Store>(&mut store, &mut derived, &mut (), &ev, &[]).is_ok()
        );
    }
    let mut gscratch = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    gx_view::chars::pull(&*store, &mut *derived, &prog, &mut *gscratch).expect("pull");

    let view = SeatView::new(Board::new(&mut *store, Some(derived.view())), 0).with_facts(&facts);
    let codes = [
        gx_core::legal::code(class::PASS, 0),
        gx_core::legal::code(class::CAST, 2),
    ];
    let dec = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 2,
        tag: 0,
    };
    let pending = Pending::of(&dec, &codes).with_facts(&facts);

    // Encode both Rows2 (for FRONT_CARDLIB=6) and Rows4 (for FRONT_KEYED_CARDLIB=7).
    let encode_obs = |enc: &dyn SeatEncoder| -> Owned {
        let s = enc.schema();
        let mut cells = vec![0i32; s.cells()];
        let mut rows = vec![0u16; s.blocks.len()];
        let mut options = vec![0i32; 2 * usize::from(OPTION2_W)];
        let mut out = EncOut {
            cells: &mut cells,
            rows: &mut rows,
        };
        enc.encode(&view, &mut out).expect("encode state");
        let n = enc
            .encode_options(&view, &pending, &mut options)
            .expect("encode opts");
        Owned {
            cells,
            rows,
            options,
            n: n as u16,
        }
    };
    let obs2 = encode_obs(&Rows2);
    let obs4 = encode_obs(&Rows4);

    for (cfg, front, obs) in [
        (SM, FRONT_CARDLIB, &obs2),
        (mk_cfg(64, 64, 0, 0), FRONT_KEYED_CARDLIB, &obs4),
    ] {
        let bytes = test_net_front(97 + u64::from(front), cfg, front, 4, None);
        let m_no_facts = load_mlp3(&bytes, Level::detect());
        let m = load_mlp3(&bytes, Level::detect()).with_facts(Arc::clone(&facts));
        let mut sc_obs = Scratch::new(m.info());
        let mut sc_view = Scratch::new(m.info());
        let (mut out_obs, mut out_no_facts, mut out_view_cold, mut out_view_warm) = (
            vec![0; m.info().out_cells()],
            vec![0; m.info().out_cells()],
            vec![0; m.info().out_cells()],
            vec![0; m.info().out_cells()],
        );
        m.eval(
            &obs.obs(),
            m.info().all(),
            &mut sc_obs,
            &mut Out {
                cells: &mut out_obs,
            },
        )
        .expect("eval obs");
        m_no_facts
            .eval(
                &obs.obs(),
                m.info().all(),
                &mut sc_obs,
                &mut Out {
                    cells: &mut out_no_facts,
                },
            )
            .expect("eval no facts");
        assert_ne!(
            out_obs, out_no_facts,
            "front={front}: CardFacts+CardLib must affect output"
        );

        let armed = gx_alloc::check::arm();
        let n1 = m
            .eval_view(
                &view,
                Some(&pending),
                m.info().all(),
                &mut sc_view,
                &mut Out {
                    cells: &mut out_view_cold,
                },
            )
            .expect("supports eval_view")
            .expect("eval_view cold");
        let n2 = m
            .eval_view(
                &view,
                Some(&pending),
                m.info().all(),
                &mut sc_view,
                &mut Out {
                    cells: &mut out_view_warm,
                },
            )
            .expect("supports eval_view")
            .expect("eval_view warm");
        assert_eq!(armed.disarm(), 0, "front={front} eval_view must not alloc");
        assert_eq!((n1, n2), (2, 2));
        let (hits, misses) = sc_view.cache_stats();
        assert!(
            hits > 0 && misses > 0,
            "front={front}: expected cache hits on second eval_view"
        );
        assert_eq!(
            out_view_cold, out_obs,
            "front={front}: eval_view (cold) must match eval bit-for-bit"
        );
        assert_eq!(
            out_view_warm, out_obs,
            "front={front}: eval_view (warm) must match eval bit-for-bit"
        );
    }
}

#[test]
fn front6_eval_keyed_obs_and_eval_view_cardlib_fallback_match_bit_exact() {
    use std::sync::Arc;

    use gx_core::control::{Decision, DecisionKind, Topic};
    use gx_core::legal::class;
    use gx_encode::facts::{CARDLIB_DIM, CardFacts, CardLib};
    use gx_encode::rows::{OPTION2_W, Rows2, Rows4};
    use gx_encode::view::{Board, Pending, SeatView};
    use gx_encode::{Out as EncOut, SeatEncoder};
    use gx_state::event::{Event, emit};
    use gx_state::journal::NoJournal;
    use gx_state::store::n4;
    use gx_state::zone::{self, Cause, Pos, pack_dest};
    use gx_view::ce::part::{Face, Program};
    use gx_view::chars::kw;
    use gx_view::derive::Buffer as _;

    struct TwoCardProg([Face; 3]);
    impl Program for TwoCardProg {
        fn face(&self, card: u16, _face: u8) -> Face {
            self.0.get(usize::from(card)).copied().unwrap_or_default()
        }
    }

    let mut faces = [Face::default(); 3];
    (
        faces[1].types,
        faces[1].mana_value,
        faces[1].power,
        faces[1].toughness,
        faces[1].keywords,
    ) = (1 << 3, 2, 3, 2, kw::FLYING);
    (
        faces[2].types,
        faces[2].mana_value,
        faces[2].power,
        faces[2].toughness,
        faces[2].keywords,
    ) = (1 << 3, 4, 4, 4, kw::TRAMPLE);
    let prog = TwoCardProg(faces);

    // 31-bit keys strictly above u16::MAX so accidental u16 truncation would miss.
    let keys = [0x1234_5678i32, 0x2345_6789i32];
    let mut v1 = [0u8; CARDLIB_DIM];
    let mut v2 = [0u8; CARDLIB_DIM];
    for i in 0..CARDLIB_DIM {
        v1[i] = ((i * 7 + 13) & 0x7f) as u8;
        v2[i] = ((i * 11 + 29) & 0x7f) as u8;
    }
    let mut gxcl = Vec::with_capacity(24 + 2 * (4 + CARDLIB_DIM));
    gxcl.extend_from_slice(b"GXCL");
    gxcl.extend_from_slice(&1u32.to_le_bytes());
    gxcl.extend_from_slice(&(CARDLIB_DIM as u32).to_le_bytes());
    gxcl.extend_from_slice(&2u32.to_le_bytes());
    gxcl.extend_from_slice(&0xface_b00cu64.to_le_bytes());
    for (ck, v) in [(keys[0], v1), (keys[1], v2)] {
        gxcl.extend_from_slice(&ck.to_le_bytes());
        gxcl.extend_from_slice(&v);
    }
    let lib = Arc::new(CardLib::parse(&gxcl).unwrap());
    let facts_no_lib = Arc::new(
        CardFacts::build(&prog, 2)
            .with_keys(&keys)
            .unwrap()
            .without_cardlib(),
    );
    let facts_full = Arc::new(
        CardFacts::build(&prog, 2)
            .with_keys(&keys)
            .unwrap()
            .with_cardlib_shared(Arc::clone(&lib)),
    );
    let facts_only_lib = Arc::new(CardFacts::from_cardlib(Arc::clone(&lib)));

    let mut store = Box::new(n4::Store::EMPTY);
    let mut derived = Box::new(n4::Derived::ZERO);
    let bf = zone::battlefield(4);
    for (slot, card) in [(0u32, 1u32), (1, 2)] {
        let ev = Event::zone_move(0, slot, pack_dest(bf, Pos::Bottom), Cause::Create).with_b(card);
        assert!(
            emit::<NoJournal, (), n4::Store>(&mut store, &mut derived, &mut (), &ev, &[]).is_ok()
        );
    }
    let mut gscratch = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    gx_view::chars::pull(&*store, &mut *derived, &prog, &mut *gscratch).unwrap();

    let dec = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 1,
        tag: 0,
    };
    let codes = [gx_core::legal::code(class::PASS, 0)];
    let pend_full = Pending::of(&dec, &codes).with_facts(&facts_full);
    let pend_no_lib = Pending::of(&dec, &codes).with_facts(&facts_no_lib);

    let enc_one = |enc: &dyn SeatEncoder, v: &SeatView<'_>| -> Owned {
        let s = enc.schema();
        let (mut cells, mut rows, mut options) = (
            vec![0i32; s.cells()],
            vec![0u16; s.blocks.len()],
            vec![0i32; usize::from(OPTION2_W)],
        );
        enc.encode(
            v,
            &mut EncOut {
                cells: &mut cells,
                rows: &mut rows,
            },
        )
        .unwrap();
        let n = enc.encode_options(v, &pend_full, &mut options).unwrap();
        Owned {
            cells,
            rows,
            options,
            n: n as u16,
        }
    };
    let (obs2, obs4) = {
        let view_full =
            SeatView::new(Board::new(&mut *store, Some(derived.view())), 0).with_facts(&facts_full);
        (enc_one(&Rows2, &view_full), enc_one(&Rows4, &view_full))
    };

    let b6 = test_net_front(41, SM, FRONT_CARDLIB, 4, None);
    let m6 = load_mlp3(&b6, Level::detect()).with_facts(Arc::clone(&facts_full));
    let m6_fb = load_mlp3(&b6, Level::detect()).with_facts(Arc::clone(&facts_only_lib));
    let mut sc = Scratch::new(m6.info());
    let (mut o_r2, mut o_r4, mut o_view_full, mut o_view_fb) = (
        vec![0; m6.info().out_cells()],
        vec![0; m6.info().out_cells()],
        vec![0; m6.info().out_cells()],
        vec![0; m6.info().out_cells()],
    );
    m6.eval(
        &obs2.obs(),
        m6.info().all(),
        &mut sc,
        &mut Out { cells: &mut o_r2 },
    )
    .unwrap();
    m6.eval_keyed_obs(
        &obs4.obs(),
        m6.info().all(),
        &mut sc,
        &mut Out { cells: &mut o_r4 },
    )
    .unwrap();
    assert_eq!(
        o_r4, o_r2,
        "front=6 eval_keyed_obs(ROWS_4) must match eval(ROWS_2) bit-for-bit"
    );

    {
        let view_full =
            SeatView::new(Board::new(&mut *store, Some(derived.view())), 0).with_facts(&facts_full);
        m6.eval_view(
            &view_full,
            Some(&pend_full),
            m6.info().all(),
            &mut sc,
            &mut Out {
                cells: &mut o_view_full,
            },
        )
        .unwrap()
        .unwrap();
    }
    {
        let view_no_lib = SeatView::new(Board::new(&mut *store, Some(derived.view())), 0)
            .with_facts(&facts_no_lib);
        let armed = gx_alloc::check::arm();
        m6_fb
            .eval_view(
                &view_no_lib,
                Some(&pend_no_lib),
                m6_fb.info().all(),
                &mut sc,
                &mut Out {
                    cells: &mut o_view_fb,
                },
            )
            .unwrap()
            .unwrap();
        assert_eq!(armed.disarm(), 0, "eval_view fallback must not allocate");
    }
    assert_eq!(
        o_view_fb, o_view_full,
        "eval_view must fall back to self.facts CardLib when view facts lack CardLib"
    );

    // Compact 72B Scratch upgrades cleanly via fit() for 136B front=6.
    let b3 = test_net_front(42, SM, FRONT, 4, None);
    let m3 = load_mlp3(&b3, Level::detect());
    let mut sc3 = Scratch::new(m3.info());
    assert!(sc3.fits(m3.info()));
    assert!(!sc3.fits(m6.info()));
    sc3.fit(m6.info());
    assert!(sc3.fits(m6.info()));
}
