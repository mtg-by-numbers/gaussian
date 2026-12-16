use gx_encode::Registry;
use gx_encode::rows::{ROWS_1, ROWS_2, ROWS_4};

use crate::file::{LoadError, Spec, read, write};
use crate::mlp3::{
    Cfg, EDGE_DISABLED, FRONT, FRONT_KEYED, FRONT_NO_FACTS, LAYER_COUNT, MAJOR, NAME, PolicyHead,
    read_layers, route_policy_head, scratch_bytes, scratch_cells, test_net, test_net_default,
};
use crate::model::{HeadSpec, ModelInfo, Norm, Shape, Unit};

const SM: Cfg = Cfg {
    d_obj: 16,
    d_hid: 32,
    d_opt: 16,
    d_pol: 16,
    ..Cfg::DEFAULT
};
type RawLayers = Vec<(u8, u32, u32, Vec<u8>)>;

fn load(b: &[u8]) -> Result<(crate::mlp3::Layers, usize, Option<usize>), LoadError> {
    let reg = Registry::builtin();
    let (net, schema) = read(b, &reg)?;
    read_layers(&net, schema)
}

fn edit(b: &[u8], f: impl Fn(&mut ModelInfo), g: impl Fn(&mut RawLayers)) -> Vec<u8> {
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
