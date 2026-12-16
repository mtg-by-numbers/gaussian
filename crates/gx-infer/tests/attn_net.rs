//! `attn/1` (Perceiver / ISAB over `rows/3`, `front = 3`) integration tests:
//! round-trip `gxnet/2` load, `Archs::builtin()` and `Archs::for_level`,
//! full `gx_infer::kit::check` at every SIMD level, edge cases (`N=0,1,60`,
//! `M=0,1,32`), `eval_view` vs `eval` bit-exact parity, zero-alloc under
//! `gx_alloc::check::arm()`, custom `Cfg` shapes, and malformed net refusals.

gx_alloc::install!();

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::facts::CardFacts;
use gx_encode::rows::{ROWS_1, ROWS_2, Rows2};
use gx_encode::view::{Board, Pending};
use gx_encode::{Out as EncOut, Registry, SeatEncoder, SeatView};
use gx_infer::attn::{Cfg, test_net, test_net_cfg};
use gx_infer::file::{Archs, LoadError, Spec, load, read, write};
use gx_infer::kit::{Check, check, fixed, gold};
use gx_infer::model::{HeadSpec, Heads, ModelInfo, Norm, Obs, Out, POT, Scratch, Shape, Unit};
use gx_simd::{Level, Tier};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::NoProgram;

fn loaded(b: &[u8], level: Level) -> Result<gx_infer::Loaded, LoadError> {
    load(b, &Registry::builtin(), &Archs::for_level(level))
}

#[test]
fn default_param_count_and_builtin_registration() {
    assert_eq!(Cfg::DEFAULT.param_count(), 37_410);
    let bytes = test_net(7, 4, None);
    let m = load(&bytes, &Registry::builtin(), &Archs::builtin()).expect("builtin loads attn/1");
    assert_eq!(m.info().arch, "attn");
    assert_eq!(m.info().major, 1);
    assert_eq!(m.info().front, 3);
    assert!(m.info().exact);
}

#[test]
fn passes_kit_and_matches_across_all_simd_levels() {
    let top = Level::detect();
    let levels: Vec<Level> = top.available().collect();
    for &t in &Tier::ALL {
        assert!(top.cap(t) <= top, "a cap never raises");
    }
    let m_scalar = loaded(&test_net(7, 4, None), Level::SCALAR).expect("scalar loads");
    let g_scalar = gold(m_scalar.as_ref(), &ROWS_2).expect("gold digests");

    for l in levels {
        let m = loaded(&test_net(7, 4, Some(g_scalar)), l).expect("loads with GOLD");
        assert_eq!(m.info().gold, Some(g_scalar));
        let g = gold(m.as_ref(), &ROWS_2).expect("digests");
        assert_eq!(g, g_scalar, "level {} diverged from scalar", l.name());
        let rep = check(m.as_ref(), &ROWS_2, &[]).expect("passes kit");
        assert!(rep.gold && rep.rotations > 0 && rep.batches == 2, "{rep:?}");
    }

    // Also passes kit for 3 seats.
    let m3 = loaded(&test_net(7, 3, None), Level::SCALAR).expect("3 seats");
    assert!(check(m3.as_ref(), &ROWS_2, &[]).is_ok());

    // Wrong golden digest fails Check::Gold.
    let bad = loaded(
        &test_net(7, 4, Some([g_scalar[0], g_scalar[1] ^ 1])),
        Level::SCALAR,
    )
    .expect("loads");
    let err = check(bad.as_ref(), &ROWS_2, &[]).expect_err("wrong gold fails");
    assert_eq!(err.check, Check::Gold);
}

#[test]
fn edge_cases_objects_and_options_and_zero_alloc() {
    let m = loaded(&test_net(11, 4, None), Level::detect()).expect("loads");
    let info = m.info();
    let mut scratch = Scratch::new(info);
    let mut out_buf = vec![0i32; info.out_cells()];

    let base = fixed(&ROWS_2, 0);
    for &n_obj in &[0u16, 1, 60] {
        for &n_opt in &[0u16, 1, 32] {
            let mut x = base.clone();
            x.rows[2] = n_obj;
            x.n = n_opt;
            x.options.truncate(ROWS_2.option_cells(usize::from(n_opt)));

            // Value-only eval (skips policy head) — must allocate 0 bytes.
            let armed = gx_alloc::check::arm();
            {
                let mut out = Out {
                    cells: &mut out_buf,
                };
                m.eval(&x.obs(), Heads::one(0), &mut scratch, &mut out)
                    .expect("value-only eval");
            }
            assert_eq!(armed.disarm(), 0, "value-only eval allocated");
            let val_only: Vec<i32> = out_buf[..4].to_vec();
            assert_eq!(val_only.iter().copied().sum::<i32>(), POT);

            // Full value + policy eval — must allocate 0 bytes and match value bit-for-bit.
            let armed = gx_alloc::check::arm();
            {
                let mut out = Out {
                    cells: &mut out_buf,
                };
                m.eval(&x.obs(), info.all(), &mut scratch, &mut out)
                    .expect("full eval");
            }
            assert_eq!(armed.disarm(), 0, "full eval allocated");
            assert_eq!(&out_buf[..4], &val_only[..]);
            assert_eq!(out_buf[..4].iter().copied().sum::<i32>(), POT);
        }
    }
}

#[test]
fn eval_view_matches_eval_bit_for_bit_with_zero_alloc() {
    let mut g = Box::new(n4::Store::EMPTY);
    let mut derived = Box::new(n4::Derived::ZERO);
    for (slot, dest, card) in [
        (0u32, pack_dest(zone::hand(0), Pos::Bottom), 1u32),
        (1, pack_dest(zone::battlefield(4), Pos::Bottom), 2),
        (2, pack_dest(zone::battlefield(4), Pos::Bottom), 3),
    ] {
        let ev = Event::zone_move(0, slot, dest, Cause::Create).with_b(card);
        assert!(emit::<NoJournal, (), n4::Store>(&mut g, &mut derived, &mut (), &ev, &[]).is_ok());
    }

    let facts = CardFacts::build(&NoProgram, 4);
    let m = loaded(&test_net(19, 4, None), Level::detect()).expect("loads");
    let info = m.info();
    let mut scratch = Scratch::new(info);

    // 1. Leaf eval (p = None, value only) with SeatView::with_facts.
    let v = SeatView::new(Board::new(&mut *g, None), 0).with_facts(&facts);
    let mut enc_cells = vec![0i32; ROWS_2.cells()];
    let mut enc_rows = vec![0u16; ROWS_2.blocks.len()];
    let mut enc = EncOut {
        cells: &mut enc_cells,
        rows: &mut enc_rows,
    };
    Rows2.encode(&v, &mut enc).expect("encode");

    let mut out_obs = vec![0i32; info.out_cells()];
    let obs = Obs {
        cells: &enc_cells,
        rows: &enc_rows,
        options: &[],
        n: 0,
    };
    m.eval(
        &obs,
        Heads::one(0),
        &mut scratch,
        &mut Out {
            cells: &mut out_obs,
        },
    )
    .expect("eval obs");

    let mut out_view = vec![0i32; info.out_cells()];
    let armed = gx_alloc::check::arm();
    let res = m
        .eval_view(
            &v,
            None,
            Heads::one(0),
            &mut scratch,
            &mut Out {
                cells: &mut out_view,
            },
        )
        .expect("supports eval_view")
        .expect("eval_view ok");
    assert_eq!(armed.disarm(), 0, "eval_view leaf allocated");
    assert_eq!(res, 0);
    assert_eq!(&out_view[..4], &out_obs[..4]);

    // 2. Decision eval (p = Some(&Pending), value + policy).
    let codes = [code(class::PASS, 0)];
    let dec = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 1,
        tag: 0,
    };
    let p = Pending::of(&dec, &codes).with_facts(&facts);
    let mut enc_opts = vec![0i32; ROWS_2.option_cells(1)];
    let n_opts = Rows2
        .encode_options(&v, &p, &mut enc_opts)
        .expect("encode opts");
    assert_eq!(n_opts, 1);

    let obs_p = Obs {
        cells: &enc_cells,
        rows: &enc_rows,
        options: &enc_opts,
        n: 1,
    };
    out_obs.fill(0);
    m.eval(
        &obs_p,
        info.all(),
        &mut scratch,
        &mut Out {
            cells: &mut out_obs,
        },
    )
    .expect("eval obs policy");

    out_view.fill(0);
    let armed = gx_alloc::check::arm();
    let res = m
        .eval_view(
            &v,
            Some(&p),
            info.all(),
            &mut scratch,
            &mut Out {
                cells: &mut out_view,
            },
        )
        .expect("supports eval_view")
        .expect("eval_view policy ok");
    assert_eq!(armed.disarm(), 0, "eval_view policy allocated");
    assert_eq!(res, 1);
    let pol_at = info.offset(1);
    assert_eq!(&out_view[..4], &out_obs[..4]);
    assert_eq!(out_view[pol_at], out_obs[pol_at]);
}

#[test]
fn custom_cfg_shapes_load_and_pass_kit() {
    let cfg = Cfg {
        k_latents: 2,
        d_model: 16,
        n_heads: 2,
        d_seat: 16,
        h_trunk: 96,
        d_opt: 16,
        d_pol: 16,
        attn_shift: 10,
    };
    let bytes = test_net_cfg(42, 4, cfg, None);
    let m = loaded(&bytes, Level::detect()).expect("custom cfg loads");
    let rep = check(m.as_ref(), &ROWS_2, &[]).expect("custom cfg passes kit");
    assert!(rep.rotations > 0 && rep.batches == 2);
}

fn edit(
    b: &[u8],
    f: impl Fn(&mut ModelInfo),
    g: impl Fn(&mut Vec<(u8, u32, u32, Vec<u8>)>),
) -> Vec<u8> {
    let reg = Registry::builtin();
    let (net, _) = read(b, &reg).expect("reads");
    let mut info = net.info.clone();
    f(&mut info);
    let mut ls: Vec<(u8, u32, u32, Vec<u8>)> = net
        .layers
        .iter()
        .map(|l| (l.kind, l.k, l.n, net.data(l).to_vec()))
        .collect();
    g(&mut ls);
    let layers: Vec<(u8, u32, u32, &[u8])> =
        ls.iter().map(|(a, k, n, d)| (*a, *k, *n, &d[..])).collect();
    write(&Spec {
        info: &info,
        layers: &layers,
        extra: &[],
    })
}

fn refusal(b: &[u8]) -> LoadError {
    loaded(b, Level::SCALAR).err().expect("refused")
}

#[test]
fn malformed_attn_nets_are_refused_by_name() {
    let net = test_net(7, 4, None);
    let keep = |_: &mut Vec<(u8, u32, u32, Vec<u8>)>| {};

    // Wrong encoder / wrong front.
    let b = edit(
        &net,
        |i| (i.encoder, i.encoder_hash) = ("rows/1".into(), ROWS_1.hash()),
        keep,
    );
    assert_eq!(
        refusal(&b),
        LoadError::Front {
            front: 3,
            encoder: "rows/1".into()
        }
    );
    assert_eq!(
        refusal(&edit(&net, |i| i.front = 1, keep)),
        LoadError::Front {
            front: 1,
            encoder: "rows/2".into()
        }
    );

    // Unknown head / missing value head.
    let extra = HeadSpec {
        name: "clock".into(),
        shape: Shape::Seat,
        len: 4,
        unit: Unit::Count,
        norm: Norm::None,
    };
    assert_eq!(
        refusal(&edit(&net, |i| i.heads.push(extra.clone()), keep)),
        LoadError::Head("clock".into())
    );
    assert_eq!(
        refusal(&edit(&net, |i| i.heads.retain(|h| h.name != "value"), keep)),
        LoadError::Head("value".into())
    );

    // Truncated layer table.
    assert!(matches!(
        refusal(&edit(
            &net,
            |_| {},
            |ls| {
                ls.pop();
            }
        )),
        LoadError::Shape(_)
    ));

    // Zero requant shift in hidden dense layer (obj_in, layer 1).
    assert!(matches!(
        refusal(&edit(
            &net,
            |_| {},
            |ls| {
                let n = ls[1].3.len();
                ls[1].3[n - 4..n].copy_from_slice(&0u32.to_le_bytes());
            }
        )),
        LoadError::Shape(_)
    ));

    // Softmax shift > 24 in val_head (layer 14).
    assert!(matches!(
        refusal(&edit(
            &net,
            |_| {},
            |ls| {
                let n = ls[14].3.len();
                ls[14].3[n - 4..n].copy_from_slice(&25u32.to_le_bytes());
            }
        )),
        LoadError::Shape(_)
    ));
}

#[test]
fn stage1_entity_cache_is_bit_exact_zero_alloc_and_high_hit_rate() {
    let m1 = loaded(&test_net(23, 4, None), Level::detect()).expect("loads m1");
    let m2 = loaded(&test_net(29, 4, None), Level::detect()).expect("loads m2");
    let info = m1.info();
    let mut cached = Scratch::new(info);
    let mut out_cached = vec![0i32; info.out_cells()];
    let mut out_fresh = vec![0i32; info.out_cells()];

    // Locate the object block inside ROWS_2 so we can perturb 1-2 objects per MCTS step.
    let obj_off: usize = ROWS_2.blocks[..2]
        .iter()
        .map(|b| b.rows.max() * b.width())
        .sum();
    let obj_w = ROWS_2.blocks[2].width();

    let mut x = fixed(&ROWS_2, 0);
    x.rows[2] = 48;
    x.n = 12;
    x.options.truncate(ROWS_2.option_cells(usize::from(x.n)));

    // 20 simulated MCTS steps: each step mutates 1 object (e.g. tapping a land or attacking).
    for step in 0..20usize {
        if step > 0 {
            let slot = (step * 3) % usize::from(x.rows[2]);
            let cell = obj_off + slot * obj_w + (step % obj_w);
            x.cells[cell] = x.cells[cell].wrapping_add(1);
        }

        // Fresh scratch (cold cache) as bit-exact reference.
        let mut fresh = Scratch::new(info);
        out_fresh.fill(0);
        m1.eval(
            &x.obs(),
            info.all(),
            &mut fresh,
            &mut Out {
                cells: &mut out_fresh,
            },
        )
        .expect("fresh eval");

        // Warm cached scratch under armed zero-alloc guard.
        out_cached.fill(0);
        let armed = gx_alloc::check::arm();
        m1.eval(
            &x.obs(),
            info.all(),
            &mut cached,
            &mut Out {
                cells: &mut out_cached,
            },
        )
        .expect("cached eval");
        assert_eq!(armed.disarm(), 0, "cached eval allocated on step {step}");
        assert_eq!(
            out_cached, out_fresh,
            "cached output diverged from fresh on step {step}"
        );
    }

    let (hits, misses) = cached.cache_stats();
    let total = hits + misses;
    assert_eq!(total, 20 * 48);
    assert!(
        hits * 100 > total * 80,
        "expected >80% hit rate on MCTS-like sequence, got {hits}/{total}"
    );

    // Switching to a different model on the same Scratch invalidates by digest and stays bit-exact.
    let mut fresh2 = Scratch::new(m2.info());
    out_fresh.fill(0);
    m2.eval(
        &x.obs(),
        m2.info().all(),
        &mut fresh2,
        &mut Out {
            cells: &mut out_fresh,
        },
    )
    .expect("fresh m2");
    out_cached.fill(0);
    let armed = gx_alloc::check::arm();
    m2.eval(
        &x.obs(),
        m2.info().all(),
        &mut cached,
        &mut Out {
            cells: &mut out_cached,
        },
    )
    .expect("cached m2");
    assert_eq!(armed.disarm(), 0, "model switch allocated");
    assert_eq!(out_cached, out_fresh, "model switch diverged");
}

/// A net trained without card facts (front end 5) reads none in play: a view
/// with facts attached gives what its rows give. Front end 3 reads them, so
/// the same net under it answers otherwise: the fault this front end ends.
#[test]
fn a_net_trained_without_facts_ignores_the_facts_of_the_view() {
    use gx_bench::transition::n4::{Dv, RealWorld, St};
    let start = RealWorld::commander_game(3, gx_core::control::game::Options { autopay: true });
    let Some((mut w, mut d, _)) = start.expect("starts") else {
        println!("attn_net: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    for _ in 0..120 {
        match w.play(&d).expect("plays") {
            gx_core::control::Outcome::Decision(next) => d = next,
            _ => break,
        }
    }
    let mut codes = [0u32; 512];
    let (st, _, prog, _) = w.posed(&d, &mut codes);
    let (mut g, mut dv): (Box<St>, _) = (Box::new(*st), Box::new(Dv::ZERO));
    let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    assert!(gx_view::chars::pull(&*g, &mut *dv, &prog, &mut *x).is_ok());
    let facts = CardFacts::build(&prog, 200);
    let with_front = |front: u32| {
        let b = test_net(19, 4, None);
        let (net, _) = gx_infer::file::read(&b, &Registry::builtin()).expect("reads");
        let mut info = net.info.clone();
        info.front = front;
        let layers: Vec<_> = net
            .layers
            .iter()
            .map(|l| (l.kind, l.k, l.n, net.data(l)))
            .collect();
        let spec = gx_infer::file::Spec {
            info: &info,
            layers: &layers,
            extra: &[],
        };
        loaded(&gx_infer::file::write(&spec), Level::SCALAR).expect("loads")
    };
    let mut value = |front: u32, facts: Option<&CardFacts>| {
        let m = with_front(front);
        let ch = Some(gx_view::derive::Buffer::view(&*dv));
        let mut v = SeatView::new(Board::new(&mut *g, ch), 0);
        if let Some(f) = facts {
            v = v.with_facts(f);
        }
        let mut cells = vec![0i32; m.info().out_cells()];
        let mut out = Out { cells: &mut cells };
        let mut s = Scratch::new(m.info());
        m.eval_view(&v, None, Heads::one(0), &mut s, &mut out)
            .expect("a live path")
            .expect("evaluates");
        cells.truncate(4);
        cells
    };
    let blind = value(3, None);
    assert_ne!(value(3, Some(&facts)), blind, "front end 3 reads the facts");
    assert_eq!(value(5, Some(&facts)), blind, "front end 5 reads none");
    assert_eq!(value(5, None), blind);
}

#[test]
fn one_fitted_scratch_serves_two_nets_like_their_own() {
    let a = loaded(&test_net(23, 4, None), Level::detect()).expect("loads");
    let b = loaded(&test_net(29, 4, None), Level::detect()).expect("loads");
    let x = fixed(&ROWS_2, 0);
    let mut shared = Scratch::default();
    for m in [&a, &b, &a] {
        let info = m.info();
        assert!(!shared.fits(info) || shared.cells().len() >= info.scratch as usize);
        shared.fit(info);
        assert!(shared.fits(info));
        let mut own = Scratch::new(info);
        assert_eq!(own.parts().1.len(), info.scratch_bytes as usize);
        let (mut got, mut want) = (vec![0i32; info.out_cells()], vec![0i32; info.out_cells()]);
        m.eval(&x.obs(), info.all(), &mut shared, &mut Out { cells: &mut got })
            .expect("shared");
        m.eval(&x.obs(), info.all(), &mut own, &mut Out { cells: &mut want })
            .expect("own");
        assert_eq!(got, want, "a fitted scratch gives its own net's output");
    }
}

#[test]
fn front_cardlib_passes_kit_simd_and_shared_scratch_with_front3() {
    use gx_infer::attn::{Cfg, FRONT_CARDLIB, test_net_cfg_front};

    let b6 = test_net_cfg_front(71, 4, Cfg::DEFAULT, FRONT_CARDLIB, None);
    let m_scalar = loaded(&b6, Level::SCALAR).expect("scalar cardlib loads");
    let m_fast = loaded(&b6, Level::detect()).expect("fast cardlib loads");

    // Full kit conformance (zero alloc, batch == single, rotations, bounds).
    check(m_fast.as_ref(), &ROWS_2, &[]).expect("FRONT_CARDLIB passes kit");

    // Scalar vs detected SIMD parity + cold-vs-warm ObjCache parity.
    let x = fixed(&ROWS_2, 0);
    let mut s_scalar = Scratch::new(m_scalar.info());
    let mut s_fast = Scratch::new(m_fast.info());
    let mut out_scalar = vec![0i32; m_scalar.info().out_cells()];
    let mut out_cold = vec![0i32; m_fast.info().out_cells()];
    let mut out_warm = vec![0i32; m_fast.info().out_cells()];
    m_scalar
        .eval(
            &x.obs(),
            m_scalar.info().all(),
            &mut s_scalar,
            &mut Out {
                cells: &mut out_scalar,
            },
        )
        .expect("scalar");
    m_fast
        .eval(
            &x.obs(),
            m_fast.info().all(),
            &mut s_fast,
            &mut Out {
                cells: &mut out_cold,
            },
        )
        .expect("cold");
    m_fast
        .eval(
            &x.obs(),
            m_fast.info().all(),
            &mut s_fast,
            &mut Out {
                cells: &mut out_warm,
            },
        )
        .expect("warm");
    assert_eq!(out_cold, out_scalar, "FRONT_CARDLIB SIMD matches scalar");
    assert_eq!(out_warm, out_scalar, "FRONT_CARDLIB ObjCache warm matches cold");

    // One Scratch shared across FRONT (72B) and FRONT_CARDLIB (136B) nets.
    let b3 = test_net(73, 4, None);
    let m3 = loaded(&b3, Level::detect()).expect("front=3 loads");
    let mut shared = Scratch::default();
    for m in [&m3, &m_fast, &m3, &m_fast] {
        shared.fit(m.info());
        let mut own = Scratch::new(m.info());
        let (mut got, mut want) = (
            vec![0i32; m.info().out_cells()],
            vec![0i32; m.info().out_cells()],
        );
        m.eval(&x.obs(), m.info().all(), &mut shared, &mut Out { cells: &mut got })
            .expect("shared");
        m.eval(&x.obs(), m.info().all(), &mut own, &mut Out { cells: &mut want })
            .expect("own");
        assert_eq!(got, want, "shared scratch across front=3 and front=6 matches");
    }
}
