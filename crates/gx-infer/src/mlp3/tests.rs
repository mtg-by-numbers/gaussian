use gx_encode::rows::v3::NO_OBJ;
use gx_encode::rows::{LIBRARY_CARD, OBJECT, ROWS_1, ROWS_2, ROWS_4, SEAT};
use gx_encode::{Registry, Schema};
use gx_simd::Level;

use crate::file::{Archs, LoadError, Spec, load as load_file, read, write};
use crate::kit::{Owned, check, fixed};
use crate::mlp3::{
    Cfg, EDGE_DISABLED, FRONT, FRONT_KEYED, FRONT_NO_FACTS, LAYER_COUNT, MAJOR, Mlp3, NAME,
    PolicyHead, read_layers, route_policy_head, scratch_bytes, scratch_cells, test_net,
    test_net_default,
};
use crate::model::{HeadSpec, Model, ModelInfo, Norm, Out, POT, Scratch, Shape, Unit};

pub(super) const SM: Cfg = Cfg {
    d_obj: 16,
    d_hid: 32,
    d_opt: 16,
    d_pol: 16,
    ..Cfg::DEFAULT
};
pub(super) type RawLayers = Vec<(u8, u32, u32, Vec<u8>)>;

pub(super) fn load(b: &[u8]) -> Result<(crate::mlp3::Layers, usize, Option<usize>), LoadError> {
    let reg = Registry::builtin();
    let (net, schema) = read(b, &reg)?;
    read_layers(&net, schema)
}

pub(super) fn edit(b: &[u8], f: impl Fn(&mut ModelInfo), g: impl Fn(&mut RawLayers)) -> Vec<u8> {
    let reg = Registry::builtin();
    let (net, _) = read(b, &reg).expect("reads");
    let mut info = net.info.clone();
    f(&mut info);
    let mut ls: RawLayers = net
        .layers
        .iter()
        .map(|l| (l.kind, l.k, l.n, net.data(l).to_vec()))
        .collect();
    g(&mut ls);
    let refs: Vec<_> = ls.iter().map(|(a, k, n, d)| (*a, *k, *n, &d[..])).collect();
    write(&Spec {
        info: &info,
        layers: &refs,
        extra: &[],
    })
}

#[test]
fn round_trip_unkeyed_keyed_and_edge_modes() {
    let reg = Registry::builtin();
    let cfg_of = |cards, opts, edge_shift, opt_shift| Cfg {
        cards,
        opts,
        edge_shift,
        opt_shift,
        ..SM
    };
    let cases = [
        (Cfg::DEFAULT, ROWS_2.name, FRONT),
        (cfg_of(64, 64, 0, 0), ROWS_4.name, FRONT_KEYED),
        (cfg_of(64, 0, 0, 0), ROWS_4.name, FRONT_KEYED),
        (cfg_of(0, 64, 0, 0), ROWS_4.name, FRONT_KEYED),
        (cfg_of(0, 0, EDGE_DISABLED, 0), ROWS_2.name, FRONT),
        (cfg_of(0, 0, 2, 2), ROWS_2.name, FRONT),
    ];
    for (cfg, enc, front) in cases {
        let bytes = test_net(7, cfg, 4, None);
        let (net, schema) = read(&bytes, &reg).expect("read");
        assert_eq!((net.info.arch.as_str(), net.info.major), (NAME, MAJOR));
        assert_eq!((net.info.front, schema.name), (front, enc));
        assert_eq!(net.layers.len(), LAYER_COUNT);
        let (l, val, pol) = read_layers(&net, schema).expect("read_layers");
        assert_eq!((l.cfg, val, pol), (cfg, 0, Some(1)));
        assert_eq!(l.card_table.rows(), cfg.cards as usize);
        assert_eq!(l.opt_table.rows(), cfg.opts as usize);
        assert!(scratch_cells(&cfg) > 0 && scratch_bytes(&cfg) > 0);
    }
    let def = test_net_default(7, 4, None);
    assert_eq!(def, test_net(7, Cfg::DEFAULT, 4, None));
    assert!(Cfg::DEFAULT.param_count() > 120_000);
    let nf = edit(
        &test_net(9, SM, 4, None),
        |i| i.front = FRONT_NO_FACTS,
        |_| {},
    );
    assert!(load(&nf).is_ok());
}

#[test]
fn route_policy_head_covers_all_three_heads() {
    let at = |dk: u8, topic: u8| {
        let mut opt = [0u8; 32];
        (opt[15], opt[22]) = (dk, topic);
        route_policy_head(&opt)
    };
    for dk in [0, 32, 48, 64] {
        assert_eq!(at(dk, 0), PolicyHead::Priority);
    }
    assert_eq!(
        (at(16, 0), at(16, 14)),
        (PolicyHead::Priority, PolicyHead::Priority)
    );
    for topic in [28, 56, 70, 126] {
        assert_eq!(at(16, topic), PolicyHead::Target);
    }
    assert_eq!(at(80, 0), PolicyHead::Binary);
    for topic in [42, 84, 98, 112] {
        assert_eq!(at(16, topic), PolicyHead::Binary);
    }
}

#[test]
fn malformed_configs_headers_and_layers_are_refused() {
    let bads = [
        Cfg { d_obj: 6, ..SM },
        Cfg { d_hid: 260, ..SM },
        Cfg {
            pool_shift: 25,
            ..SM
        },
        Cfg {
            edge_shift: 25,
            ..SM
        },
        Cfg { cards: 63, ..SM },
    ];
    for c in bads {
        assert!(c.validate().is_err());
    }
    assert!(Cfg::from_bytes(&[0u8; 32]).is_err());

    let u = test_net(11, SM, 4, None);
    let k = test_net(
        11,
        Cfg {
            cards: 64,
            opts: 64,
            ..SM
        },
        4,
        None,
    );
    let hdr = |b: &[u8], f: &dyn Fn(&mut ModelInfo)| load(&edit(b, f, |_| {})).err();
    let lay = |b: &[u8], g: &dyn Fn(&mut RawLayers)| load(&edit(b, |_| {}, g)).err();
    let is_front = |e: Option<LoadError>| matches!(e, Some(LoadError::Front { .. }));
    let is_shape = |e: Option<LoadError>| matches!(e, Some(LoadError::Shape(_)));

    assert!(is_front(hdr(&u, &|i| i.front = FRONT_KEYED)));
    assert!(is_front(hdr(&k, &|i| i.front = FRONT)));
    assert!(is_front(hdr(&u, &|i| (i.encoder, i.encoder_hash) =
        ("rows/1".into(), ROWS_1.hash()))));
    let extra = HeadSpec {
        name: "clock".into(),
        shape: Shape::Seat,
        len: 4,
        unit: Unit::Count,
        norm: Norm::None,
    };
    assert_eq!(
        hdr(&u, &|i| i.heads.push(extra.clone())),
        Some(LoadError::Head("clock".into()))
    );
    assert_eq!(
        hdr(&u, &|i| i.heads.retain(|h| h.name != "value")),
        Some(LoadError::Head("value".into()))
    );

    assert!(is_shape(lay(&u, &|ls| {
        ls.pop();
    })));
    assert!(is_shape(lay(&u, &|ls| ls[11].3.push(0))));
    let shift = |idx: usize, v: u32| {
        move |ls: &mut RawLayers| {
            let n = ls[idx].3.len();
            ls[idx].3[n - 4..].copy_from_slice(&v.to_le_bytes());
        }
    };
    assert!(is_shape(lay(&u, &shift(1, 0))));
    assert!(is_shape(lay(&u, &shift(5, 25))));
    assert!(is_shape(lay(&k, &|ls| {
        let n = ls[1].3.len();
        let over = i32::MAX - 127 * 128 * 72;
        ls[1].3[n - 12..n - 8].copy_from_slice(&over.to_le_bytes());
    })));
}

pub(super) fn mk_cfg(cards: u32, opts: u32, edge_shift: u8, opt_shift: u8) -> Cfg {
    Cfg {
        cards,
        opts,
        edge_shift,
        opt_shift,
        ..SM
    }
}

pub(super) fn load_mlp3(b: &[u8], lv: Level) -> Mlp3 {
    let reg = Registry::builtin();
    let (net, schema) = read(b, &reg).expect("read");
    let (l, v, p) = read_layers(&net, schema).expect("read_layers");
    Mlp3::new(net.info, l, v, p, lv)
}

pub(super) fn eval_one(m: &Mlp3, x: &Owned, pos: u16) -> Vec<i32> {
    let (mut cells, mut s) = (vec![0; m.info().out_cells()], Scratch::new(m.info()));
    let mut out = Out { cells: &mut cells };
    let r = m.eval_obs(&x.obs(), pos, m.info().all(), &mut s, &mut out);
    assert_eq!(r, Ok(()));
    cells
}

fn batch_pair(m: &dyn Model, a: &Owned, b: &Owned) -> (Vec<i32>, Vec<i32>) {
    let (mut s, n) = (Scratch::new(m.info()), m.info().out_cells());
    let (mut b0, mut b1) = (vec![0; n], vec![0; n]);
    let mut outs = [Out { cells: &mut b0 }, Out { cells: &mut b1 }];
    let r = m.eval_batch(&[a.obs(), b.obs()], m.info().all(), &mut s, &mut outs);
    assert_eq!(r, Ok(()));
    (b0, b1)
}

pub(super) fn rich_obs(s: &Schema, seats: u16, dk: i32, topic: i32, edges: bool) -> Owned {
    let mut x = fixed(s, 1);
    (x.rows[1], x.rows[2], x.rows[3], x.n) = (seats, 6, u16::from(edges) * 2, 4);
    let (so, sw) = (s.offset(1), s.blocks[1].width());
    let (oo, ow) = (s.offset(2), s.blocks[2].width());
    let (to, tw, pw) = (s.offset(3), s.blocks[3].width(), s.options.width());
    (0..usize::from(seats)).for_each(|r| x.cells[so + r * sw] = r as i32);
    let last = i32::from(seats) - 1;
    for i in 0..6usize {
        let r = &mut x.cells[oo + i * ow..oo + (i + 1) * ow];
        r[0] = if i < 4 { 1 } else { 2 };
        (r[2], r[5]) = ((i as i32 + 1) * 17, (i % usize::from(seats)) as i32);
        r[20] = if i == 1 { 0 } else { -1 };
        r[24] = if edges && i == 2 { SEAT } else { 0 };
        r[25] = if edges && i == 2 { last } else { -1 };
        r[26] = if edges && i == 3 { 2 } else { -1 };
    }
    if edges {
        x.cells[to..to + tw].copy_from_slice(&[4, 0, OBJECT, 0]);
        x.cells[to + tw..to + 2 * tw].copy_from_slice(&[5, 0, OBJECT, 2]);
    }
    x.options.truncate(4 * pw);
    for j in 0..4usize {
        let o = &mut x.options[j * pw..(j + 1) * pw];
        o[0] = if j == 0 { 0x30 } else { 0x40 };
        o[1] = if j == 3 { LIBRARY_CARD } else { OBJECT };
        o[2] = if j == 3 { 99 } else { j as i32 };
        (o[3], o[4], o[9], o[10]) = (OBJECT, ((j + 1) % 6) as i32, topic, dk);
        o[11] = if j == 1 { 2 } else { -1 };
    }
    x
}

#[test]
fn archs_load_tables_edges_zero_alloc_and_kit() {
    let reg = Registry::builtin();
    let u_bytes = test_net(7, SM, 4, None);
    let k_bytes = test_net(11, mk_cfg(64, 64, 0, 0), 2, None);
    let mb = load_file(&u_bytes, &reg, &Archs::builtin()).expect("builtin");
    assert_eq!((mb.info().arch.as_str(), mb.info().major), (NAME, MAJOR));
    assert!(check(mb.as_ref(), &ROWS_2, &[]).is_ok());
    let mk = load_file(&k_bytes, &reg, &Archs::for_level(Level::detect())).expect("for_level");
    assert!(check(mk.as_ref(), &ROWS_4, &[]).is_ok());

    let m = load_mlp3(&k_bytes, Level::detect());
    let mut s = Scratch::default();
    assert!(!s.fits(m.info()));
    s.fit(m.info());
    assert!(s.fits(m.info()));
    let x = rich_obs(&ROWS_4, 2, 1, 2, true);
    let mut c0 = vec![0; m.info().out_cells()];
    let mut out = Out { cells: &mut c0 };
    let armed = gx_alloc::check::arm();
    let r = m.eval_obs(&x.obs(), 2, m.info().all(), &mut s, &mut out);
    assert_eq!((r, armed.disarm()), (Ok(()), 0));

    let (oo, ow) = (ROWS_4.offset(2), ROWS_4.blocks[2].width());
    let pw = ROWS_4.options.width();
    let mut x0 = rich_obs(&ROWS_4, 2, 0, 0, true);
    (0..6).for_each(|i| x0.cells[oo + i * ow + 2] = 0);
    x0.options[3 * pw + 2] = 0;
    let base = eval_one(&m, &x0, NO_OBJ);
    let mut x1 = x0.clone();
    (0..4).for_each(|i| x1.cells[oo + i * ow + 2] = 5 + i as i32);
    assert_ne!(eval_one(&m, &x1, NO_OBJ)[..2], base[..2]);
    x0.options[3 * pw + 2] = 19;
    assert_ne!(eval_one(&m, &x0, NO_OBJ)[5], base[5]);

    let e_on = load_mlp3(&test_net(13, SM, 4, None), Level::SCALAR);
    let off = test_net(13, mk_cfg(0, 0, EDGE_DISABLED, 0), 4, None);
    let e_off = load_mlp3(&off, Level::SCALAR);
    let we = rich_obs(&ROWS_2, 4, 0, 0, true);
    let ne = rich_obs(&ROWS_2, 4, 0, 0, false);
    assert_eq!(eval_one(&e_off, &we, NO_OBJ), eval_one(&e_off, &ne, NO_OBJ));
    assert_ne!(eval_one(&e_on, &we, NO_OBJ), eval_one(&e_on, &ne, NO_OBJ));
}

#[test]
fn simd_parity_routed_heads_and_posing_obj() {
    let reg = Registry::builtin();
    let levels: Vec<Level> = Level::detect().available().collect();
    for (seats, cards, opts, es, os) in [
        (2u8, 0u32, 0u32, 0u8, 0u8),
        (4, 0, 0, 0, 0),
        (4, 64, 64, 0, 0),
        (2, 64, 64, EDGE_DISABLED, 0),
        (4, 0, 0, 2, 2),
    ] {
        let cfg = mk_cfg(cards, opts, es, os);
        let bytes = test_net(29 + u64::from(seats), cfg, seats, None);
        let sc = load_mlp3(&bytes, Level::SCALAR);
        let ns = usize::from(seats);
        for (dk, tp) in [(0, 0), (1, 2), (5, 0)] {
            let x = rich_obs(cfg.schema(), seats.into(), dk, tp, true);
            for pos in [NO_OBJ, 2u16] {
                let want = eval_one(&sc, &x, pos);
                assert_eq!(want[..ns].iter().sum::<i32>(), POT);
                for &lv in &levels {
                    let got = eval_one(&load_mlp3(&bytes, lv), &x, pos);
                    assert_eq!(got, want, "{}", lv.name());
                }
            }
            let (a, b) = (eval_one(&sc, &x, NO_OBJ), eval_one(&sc, &x, 2));
            assert_eq!(a[..ns], b[..ns]);
            assert_ne!(a[ns..], b[ns..]);
        }
        let x0 = rich_obs(cfg.schema(), seats.into(), 0, 0, true);
        let x1 = rich_obs(cfg.schema(), seats.into(), 1, 2, true);
        let exp = (eval_one(&sc, &x0, NO_OBJ), eval_one(&sc, &x1, NO_OBJ));
        for &lv in &levels {
            let m = load_file(&bytes, &reg, &Archs::for_level(lv)).expect("load");
            assert_eq!(batch_pair(m.as_ref(), &x0, &x1), exp, "{}", lv.name());
        }
    }

    let base = test_net(41, SM, 4, None);
    let bump = |ls: &mut RawLayers| {
        let n = ls[9].3.len();
        ls[9].3[n - 12..n - 8].copy_from_slice(&5000i32.to_le_bytes());
    };
    let ed = edit(&base, |_| {}, bump);
    let (m0, m1) = (
        load_mlp3(&base, Level::SCALAR),
        load_mlp3(&ed, Level::SCALAR),
    );
    for ((dk, tp), differs) in [((0, 0), false), ((1, 2), true), ((5, 0), false)] {
        let x = rich_obs(&ROWS_2, 4, dk, tp, true);
        let diff = eval_one(&m0, &x, NO_OBJ) != eval_one(&m1, &x, NO_OBJ);
        assert_eq!(diff, differs);
    }
    let nf = edit(&base, |i| i.front = FRONT_NO_FACTS, |_| {});
    assert!(load_file(&nf, &reg, &Archs::for_level(Level::SCALAR)).is_ok());
}
