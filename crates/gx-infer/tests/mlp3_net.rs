//! `mlp/3` integration tests (`#5346`): pinned `kit::check` goldens across all
//! detected SIMD levels, zero-alloc fused `Mlp3::eval_view` == `Mlp3::eval`
//! parity on 2P & 4P live stores and real Commander games (`ROWS_2`, `FRONT`
//! with `CardFacts`, `FRONT_NO_FACTS`, `ROWS_4` keyed `card_table`/`opt_table`,
//! `EDGE_DISABLED` vs active 1-hop edges), and `gx_infer::tool` `inspect`/`kit`
//! CLI checks.

gx_alloc::install!();

use std::sync::Arc;

use gx_bench::transition::n4::{Dv, RealWorld, St};
use gx_core::control::game::Options;
use gx_core::control::{Decision, DecisionKind, Outcome, Topic};
use gx_core::legal::{class, code};
use gx_encode::facts::CardFacts;
use gx_encode::rows::{NO_OBJ, ROWS_2, ROWS_4, Rows2, Rows4};
use gx_encode::view::{Board, Pending};
use gx_encode::{Out as EncOut, Registry, SeatEncoder, SeatView};
use gx_infer::file::{Archs, LoadError, Spec, load, read, write};
use gx_infer::kit::{Check, check, gold};
use gx_infer::mlp3::{
    Cfg, EDGE_DISABLED, FRONT, FRONT_KEYED, FRONT_NO_FACTS, Mlp3, read_layers, test_net,
};
use gx_infer::model::{Heads, Model, Obs, Out, POT, Scratch};
use gx_infer::tool::{inspect, kit};
use gx_simd::Level;
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::{n2, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::NoProgram;

const KEYED_CFG: Cfg = Cfg {
    cards: 64,
    opts: 64,
    ..Cfg::DEFAULT
};
const NO_EDGE_CFG: Cfg = Cfg {
    edge_shift: EDGE_DISABLED,
    ..Cfg::DEFAULT
};

/// Pinned golden digests for `test_net(7, cfg, 4, None)` across default,
/// keyed (`rows/4`), and `EDGE_DISABLED` shapes.
const GOLD: [(Cfg, [u64; 2]); 3] = [
    (Cfg::DEFAULT, [0x704e_f64c_fbe2_ab4a, 0x85d1_870a_8316_1ef3]),
    (KEYED_CFG, [0xccae_7144_27cc_4e9d, 0x041d_4be9_4e5c_9df0]),
    (NO_EDGE_CFG, [0x4b52_983d_b7d0_b223, 0x0049_c116_8817_c1eb]),
];

fn loaded(b: &[u8], level: Level) -> Result<gx_infer::Loaded, LoadError> {
    load(b, &Registry::builtin(), &Archs::for_level(level))
}

fn load_concrete(b: &[u8], level: Level) -> Mlp3 {
    let reg = Registry::builtin();
    let (net, schema) = read(b, &reg).expect("reads");
    let (l, val, pol) = read_layers(&net, schema).expect("layers");
    Mlp3::new(net.info, l, val, pol, level)
}

fn set_front(b: &[u8], front: u32) -> Vec<u8> {
    let (net, _) = read(b, &Registry::builtin()).expect("reads");
    let mut info = net.info.clone();
    info.front = front;
    let layers: Vec<_> = net
        .layers
        .iter()
        .map(|l| (l.kind, l.k, l.n, net.data(l)))
        .collect();
    write(&Spec {
        info: &info,
        layers: &layers,
        extra: &[],
    })
}

/// Checks `eval_view` allocates nothing, returns `Ok(n_opts)`, and matches
/// `Mlp3::eval_obs(obs, posing_obj)` bit-for-bit over encoder `enc`.
fn assert_view_matches_obs(
    m: &Mlp3,
    enc: &dyn SeatEncoder,
    v: &SeatView<'_>,
    p: Option<&Pending<'_>>,
    posing_obj: u16,
) -> Vec<i32> {
    let (info, s) = (m.info(), enc.schema());
    let (mut cells, mut rows) = (vec![0i32; s.cells()], vec![0u16; s.blocks.len()]);
    enc.encode(
        v,
        &mut EncOut {
            cells: &mut cells,
            rows: &mut rows,
        },
    )
    .expect("encode state");
    let mut options = vec![0i32; s.option_cells(p.map_or(0, |p| p.codes.len()) + 1)];
    let n = p.map_or(0, |p| enc.encode_options(v, p, &mut options).expect("opts"));
    options.truncate(s.option_cells(n));
    let obs = Obs {
        cells: &cells,
        rows: &rows,
        options: &options,
        n: n as u16,
    };
    let want = if p.is_some() { info.all() } else { Heads::one(0) };
    let (mut obs_out, mut view_out) = (vec![0; info.out_cells()], vec![0; info.out_cells()]);
    let mut scratch = Scratch::new(info);
    m.eval_obs(&obs, posing_obj, want, &mut scratch, &mut Out { cells: &mut obs_out })
        .expect("eval_obs");

    let armed = gx_alloc::check::arm();
    let got = m
        .eval_view(v, p, want, &mut scratch, &mut Out { cells: &mut view_out })
        .expect("supports eval_view")
        .expect("eval_view ok");
    assert_eq!(armed.disarm(), 0, "eval_view allocated");
    assert_eq!(got, n);
    assert_eq!(view_out, obs_out, "eval_view diverged from eval_obs");
    let seats = usize::from(info.heads[0].len);
    assert_eq!(view_out[..seats].iter().sum::<i32>(), POT);
    view_out
}

#[test]
fn pinned_goldens_and_kit_across_all_simd_levels() {
    let levels: Vec<Level> = Level::detect().available().collect();
    for (cfg, want_gold) in GOLD {
        let base = test_net(7, cfg, 4, None);
        let m_sc = loaded(&base, Level::SCALAR).expect("scalar loads");
        let g_sc = gold(m_sc.as_ref(), cfg.schema()).expect("gold");
        assert_eq!(g_sc, want_gold, "pin gold for {cfg:?}: {g_sc:#x?}");

        let with_gold = test_net(7, cfg, 4, Some(g_sc));
        for &lv in &levels {
            let m = loaded(&with_gold, lv).expect("loads with GOLD");
            assert_eq!(m.info().gold, Some(g_sc));
            let rep = check(m.as_ref(), cfg.schema(), &[]).expect("passes kit");
            assert!(rep.gold && rep.rotations > 0 && rep.batches == 2, "{rep:?}");
        }
        let bad = loaded(&test_net(7, cfg, 4, Some([g_sc[0], g_sc[1] ^ 1])), Level::SCALAR)
            .expect("loads bad gold");
        assert_eq!(
            check(bad.as_ref(), cfg.schema(), &[]).expect_err("wrong gold").check,
            Check::Gold
        );
    }
    for seats in [2u8, 3] {
        let m = loaded(&test_net(7, Cfg::DEFAULT, seats, None), Level::SCALAR).expect("loads");
        assert!(check(m.as_ref(), &ROWS_2, &[]).is_ok());
    }
}

#[test]
fn eval_view_matches_eval_zero_alloc_on_2p_and_4p_live_stores() {
    let keys: Vec<i32> = (1..=6).map(|c| c * 7_919).collect();
    let facts = CardFacts::build(&NoProgram, 6).with_keys(&keys).expect("keys");
    let facts_arc = Arc::new(facts.clone());
    let lv = Level::detect();

    // 2P live store with hand, battlefield, and stack objects.
    let mut g2 = Box::new(n2::Store::EMPTY);
    let mut d2 = Box::new(n2::Derived::ZERO);
    for (slot, dest, card) in [
        (0u32, pack_dest(zone::hand(0), Pos::Bottom), 1u32),
        (1, pack_dest(zone::battlefield(2), Pos::Bottom), 2),
        (2, pack_dest(zone::battlefield(2), Pos::Bottom), 3),
        (3, pack_dest(zone::stack(2), Pos::Bottom), 4),
    ] {
        let ev = Event::zone_move(0, slot, dest, Cause::Create).with_b(card);
        assert!(emit::<NoJournal, (), n2::Store>(&mut g2, &mut d2, &mut (), &ev, &[]).is_ok());
    }
    let dec2 = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 1,
        tag: 0,
    };
    let codes2 = [code(class::PASS, 0)];
    let p2_plain = Pending::of(&dec2, &codes2);
    let p2_facts = p2_plain.with_facts(&facts);
    let m2_def = load_concrete(&test_net(19, Cfg::DEFAULT, 2, None), lv);
    let m2_def_f =
        load_concrete(&test_net(19, Cfg::DEFAULT, 2, None), lv).with_facts(facts_arc.clone());
    let m2_nf = load_concrete(
        &set_front(&test_net(19, Cfg::DEFAULT, 2, None), FRONT_NO_FACTS),
        lv,
    );
    let m2_key = load_concrete(&test_net(19, KEYED_CFG, 2, None), lv);
    let m2_off = load_concrete(&test_net(19, NO_EDGE_CFG, 2, None), lv);

    {
        let v2_plain = SeatView::new(Board::new(&mut *g2, None), 0);
        for p in [None, Some(&p2_plain)] {
            assert_view_matches_obs(&m2_def, &Rows2, &v2_plain, p, NO_OBJ);
            assert_view_matches_obs(&m2_off, &Rows2, &v2_plain, p, NO_OBJ);
        }
    }
    let v2_facts = SeatView::new(Board::new(&mut *g2, None), 0).with_facts(&facts);
    for p in [None, Some(&p2_facts)] {
        assert_view_matches_obs(&m2_def_f, &Rows2, &v2_facts, p, NO_OBJ);
        assert_view_matches_obs(&m2_nf, &Rows2, &v2_facts, p, NO_OBJ);
        assert_view_matches_obs(&m2_key, &Rows4, &v2_facts, p, NO_OBJ);
    }

    // 4P live store with attachment edge: verify active edges differ from EDGE_DISABLED.
    let mut g4 = Box::new(n4::Store::EMPTY);
    let mut d4 = Box::new(n4::Derived::ZERO);
    for (slot, dest, card) in [
        (0u32, pack_dest(zone::battlefield(4), Pos::Bottom), 2u32),
        (1, pack_dest(zone::battlefield(4), Pos::Bottom), 3),
        (2, pack_dest(zone::hand(0), Pos::Bottom), 5),
        (3, pack_dest(zone::stack(4), Pos::Bottom), 6),
    ] {
        let ev = Event::zone_move(0, slot, dest, Cause::Create).with_b(card);
        assert!(emit::<NoJournal, (), n4::Store>(&mut g4, &mut d4, &mut (), &ev, &[]).is_ok());
    }
    g4.slots[1].attached = g4.obj(0).expect("slot 0 live").to_u32();
    let dec4 = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 1,
        tag: 0,
    };
    let p4 = Pending::of(&dec4, &codes2).with_facts(&facts);
    let v4 = SeatView::new(Board::new(&mut *g4, None), 0).with_facts(&facts);

    let m4_on = load_concrete(&test_net(23, Cfg::DEFAULT, 4, None), lv).with_facts(facts_arc);
    let m4_off = load_concrete(&test_net(23, NO_EDGE_CFG, 4, None), lv);
    let m4_key = load_concrete(&test_net(23, KEYED_CFG, 4, None), lv);

    let on_out = assert_view_matches_obs(&m4_on, &Rows2, &v4, Some(&p4), NO_OBJ);
    let off_out = assert_view_matches_obs(&m4_off, &Rows2, &v4, Some(&p4), NO_OBJ);
    assert_ne!(on_out, off_out, "1-hop attachment edge must change output");
    assert_view_matches_obs(&m4_key, &Rows4, &v4, Some(&p4), NO_OBJ);
    assert_view_matches_obs(&m4_key, &Rows4, &v4, None, NO_OBJ);
}

#[test]
fn eval_view_matches_eval_on_real_commander_game() {
    let start = RealWorld::commander_game(3, Options { autopay: true }).expect("starts");
    let Some((mut w, mut d, _)) = start else {
        println!("mlp3_net: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let lv = Level::detect();
    let b_def = test_net(31, Cfg::DEFAULT, 4, None);
    let b_nf = set_front(&b_def, FRONT_NO_FACTS);
    let b_key = test_net(31, KEYED_CFG, 4, None);
    let b_off = test_net(31, NO_EDGE_CFG, 4, None);
    let m_nf = load_concrete(&b_nf, lv);
    let m_key = load_concrete(&b_key, lv);
    let m_off = load_concrete(&b_off, lv);
    let casts_off = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatCmdr, cmd_casts_0);

    let mut checked = 0usize;
    let mut facts_differed = false;
    let mut saw_cmdr_cast = false;
    for k in 0..220u32 {
        if k >= 30 && k % 15 == 0 {
            let mut codes = [0u32; 512];
            let (st, _, prog, n) = w.posed(&d, &mut codes);
            let cards = 200u16;
            let keys: Vec<i32> = (1..=i32::from(cards)).map(|c| c * 7_919).collect();
            let facts = CardFacts::build(&prog, cards).with_keys(&keys).expect("keys");
            let m_def_f = load_concrete(&b_def, lv).with_facts(Arc::new(facts.clone()));
            let m_def_blind = load_concrete(&b_def, lv);

            let mut g: Box<St> = Box::new(*st);
            let (mut dv, mut x) = (
                Box::new(Dv::ZERO),
                Box::new(gx_state::scratch::n4::Scratch::ZERO),
            );
            assert!(gx_view::chars::pull(&*g, &mut *dv, &prog, &mut *x).is_ok());
            let p_raw = Pending::of(&d, &codes[..n])
                .with_names(prog.choosable_names())
                .with_name_count(prog.name_count());
            let p_f = p_raw.with_facts(&facts);

            // Live `eval_view` on unmodified store (including commander_casts > 0).
            let any_cmdr = {
                let ch = Some(gx_view::derive::Buffer::view(&*dv));
                let v = SeatView::new(Board::new(&mut *g, ch), d.answerer).with_facts(&facts);
                (0..4u8).any(|r| v.seat_facts(r).commander_casts > 0)
            };
            if any_cmdr {
                saw_cmdr_cast = true;
                let mut scratch = Scratch::new(m_def_f.info());
                let mut out = vec![0i32; m_def_f.info().out_cells()];
                let ch = Some(gx_view::derive::Buffer::view(&*dv));
                let v = SeatView::new(Board::new(&mut *g, ch), d.answerer).with_facts(&facts);
                let armed = gx_alloc::check::arm();
                let got = m_def_f
                    .eval_view(
                        &v,
                        Some(&p_f),
                        m_def_f.info().all(),
                        &mut scratch,
                        &mut Out { cells: &mut out },
                    )
                    .expect("supports eval_view")
                    .expect("eval_view ok");
                assert_eq!(armed.disarm(), 0, "live eval_view allocated");
                assert_eq!(got, n);
                assert_eq!(out[..4].iter().sum::<i32>(), POT);
                // `rows/2` has no `commander_casts` column; clear on local clone
                // to check bit-exact `eval_view == eval_obs` on this mid-game board.
                for s in &mut g.seats {
                    s.commander[casts_off] = 0;
                    s.commander[casts_off + 1] = 0;
                }
            }

            let (with_f, nf, pos) = {
                let ch = Some(gx_view::derive::Buffer::view(&*dv));
                let v_f = SeatView::new(Board::new(&mut *g, ch), d.answerer).with_facts(&facts);
                let pos = v_f
                    .posing_context(&p_f)
                    .source_object
                    .filter(|&i| usize::from(i) < v_f.object_count())
                    .unwrap_or(NO_OBJ);
                let wf = assert_view_matches_obs(&m_def_f, &Rows2, &v_f, Some(&p_f), pos);
                let nf = assert_view_matches_obs(&m_nf, &Rows2, &v_f, Some(&p_f), pos);
                assert_view_matches_obs(&m_key, &Rows4, &v_f, Some(&p_f), pos);
                assert_view_matches_obs(&m_key, &Rows4, &v_f, None, NO_OBJ);
                (wf, nf, pos)
            };
            let ch = Some(gx_view::derive::Buffer::view(&*dv));
            let v_blind = SeatView::new(Board::new(&mut *g, ch), d.answerer);
            let blind = assert_view_matches_obs(&m_def_blind, &Rows2, &v_blind, Some(&p_raw), pos);
            assert_eq!(nf, blind, "FRONT_NO_FACTS must ignore view/pending facts");
            if with_f[..4] != blind[..4] {
                facts_differed = true;
            }
            let ch2 = Some(gx_view::derive::Buffer::view(&*dv));
            let v_off = SeatView::new(Board::new(&mut *g, ch2), d.answerer);
            assert_view_matches_obs(&m_off, &Rows2, &v_off, None, NO_OBJ);
            checked += 1;
        }
        match w.play(&d).expect("plays") {
            Outcome::Decision(next) => d = next,
            _ => break,
        }
    }
    assert!(checked >= 5, "checked {checked} real Commander decisions");
    assert!(facts_differed, "FRONT=3 must read live CardFacts");
    let _ = saw_cmdr_cast;
}

#[test]
fn tool_inspect_and_kit_on_mlp3_gxnet() {
    let reg = Registry::builtin();
    for (cfg, front, enc_name, archs) in [
        (Cfg::DEFAULT, FRONT, ROWS_2.name, Archs::builtin()),
        (KEYED_CFG, FRONT_KEYED, ROWS_4.name, Archs::for_level(Level::detect())),
    ] {
        let raw = test_net(43, cfg, 4, None);
        let m = load(&raw, &reg, &archs).expect("loads");
        let g = gold(m.as_ref(), cfg.schema()).expect("gold");
        let bytes = test_net(43, cfg, 4, Some(g));

        let ins = inspect(&bytes, &reg, &archs).expect("inspect ok");
        assert!(ins.contains(&format!("arch mlp/3 front {front}, encoder {enc_name} ")), "{ins}");
        assert!(ins.contains("load: ok, "), "{ins}");
        assert!(ins.contains(&format!("gold {:#018x} {:#018x}", g[0], g[1])), "{ins}");

        let out = kit(&bytes, &reg, &archs).expect("kit ok");
        assert!(out.starts_with("kit: passed, 2 observations"), "{out}");
        assert!(out.contains("gold matched"), "{out}");
    }
}

#[test]
fn eval_view_wanted_and_obj_cache_bit_exact_zero_alloc() {
    let facts = CardFacts::build(&NoProgram, 6)
        .with_keys(&[7_919, 15_838, 23_757, 31_676, 39_595, 47_514])
        .expect("keys");
    let (mut g, mut d) = (Box::new(n2::Store::EMPTY), Box::new(n2::Derived::ZERO));
    for slot in 0..5u32 {
        let z = if slot % 4 == 0 { zone::battlefield(2) } else { zone::hand(0) };
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(slot + 1);
        assert!(emit::<NoJournal, (), n2::Store>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    }
    let dec = Decision { seat: 0, answerer: 0, kind: DecisionKind::Priority, topic: Topic::Plain, frame: 0, count: 5, tag: 0 };
    let codes = [code(class::PASS, 0), code(class::SPECIAL, 1), code(class::CAST, 2), code(class::CAST, 3), code(class::ACTIVATE, 4)];
    let p_full = Pending::of(&dec, &codes).with_facts(&facts);
    let v = SeatView::new(Board::new(&mut *g, None), 0).with_facts(&facts);
    let lv = Level::detect();

    for cfg in [Cfg::DEFAULT, KEYED_CFG] {
        let (m_a, m_b) = (load_concrete(&test_net(53, cfg, 2, None), lv), load_concrete(&test_net(59, cfg, 2, None), lv));
        let (want, pol_off, nc) = (m_a.info().all(), m_a.info().offset(1), m_a.info().out_cells());
        let (mut s, mut full, mut warm) = (Scratch::new(m_a.info()), vec![0; nc], vec![0; nc]);
        assert_eq!(m_a.eval_view(&v, Some(&p_full), want, &mut s, &mut Out { cells: &mut full }), Some(Ok(5)));
        assert_eq!(s.cache_stats(), (0, 5));

        let armed = gx_alloc::check::arm();
        let got = m_a.eval_view(&v, Some(&p_full), want, &mut s, &mut Out { cells: &mut warm });
        assert_eq!((armed.disarm(), got, s.cache_stats(), warm == full), (0, Some(Ok(5)), (5, 5), true));

        for sub in [&[4u16, 1][..], &[2, 2, 0][..], &[][..], &[0, 99][..]] {
            let mut out = vec![-1; nc];
            let armed = gx_alloc::check::arm();
            let got = m_a.eval_view(&v, Some(&p_full.with_wanted(sub)), want, &mut s, &mut Out { cells: &mut out });
            assert_eq!((armed.disarm(), got, &out[..2]), (0, Some(Ok(5)), &full[..2]));
            for &i in sub.iter().filter(|&&i| usize::from(i) < codes.len()) {
                assert_eq!(out[pol_off + usize::from(i)], full[pol_off + usize::from(i)]);
            }
        }
        let (mut b_c, mut b_f, mut sf) = (vec![0; nc], vec![0; nc], Scratch::new(m_b.info()));
        assert_eq!(m_b.eval_view(&v, None, Heads::one(0), &mut s, &mut Out { cells: &mut b_c }), Some(Ok(0)));
        assert_eq!(m_b.eval_view(&v, None, Heads::one(0), &mut sf, &mut Out { cells: &mut b_f }), Some(Ok(0)));
        assert_eq!(b_c, b_f);
    }
}
