//! `mlp/1` through the one loader: a seeded test net passes the model kit
//! at every level the host has (and every level capped by `GX_SIMD`'s
//! rule), its golden digests ride in its `GOLD` section and are pinned here,
//! and each malformed net is refused by name: another encoder or front end,
//! a head the architecture does not answer, a missing `value`, a layer of
//! another shape, a shift out of range.

gx_alloc::install!();

use gx_encode::Registry;
use gx_encode::rows::{ROWS_1, ROWS_2};
use gx_infer::Loaded;
use gx_infer::file::{Archs, LoadError, Spec, load, read, write};
use gx_infer::kit::{Check, check, gold};
use gx_infer::mlp::{MlpArch, test_net};
use gx_infer::model::{HeadSpec, ModelInfo, Norm, Shape, Unit};
use gx_simd::{Level, Tier};

/// `test_net(7, 4)`'s golden digests: a change is a contract change of
/// `mlp/1`, its front end or the kernels, and says so.
const GOLD_7: [u64; 2] = [0xf47d_c703_7623_a32e, 0xf4b3_e771_e5f1_75f5];

fn archs(level: Level) -> Archs {
    let mut a = Archs::builtin();
    assert!(a.register(Box::new(MlpArch { level })).is_ok());
    a
}

fn loaded(b: &[u8], level: Level) -> Result<Loaded, LoadError> {
    load(b, &Registry::builtin(), &archs(level))
}

#[test]
fn the_test_net_passes_the_kit_with_pinned_goldens_at_every_level() {
    let top = Level::detect();
    let levels: Vec<Level> = top.available().collect();
    println!(
        "levels: {:?}",
        levels.iter().map(|l| l.name()).collect::<Vec<_>>()
    );
    for &t in &Tier::ALL {
        assert!(top.cap(t) <= top, "a cap never raises");
    }
    for l in levels {
        let m = loaded(&test_net(7, 4, None), l).expect("loads");
        let g = gold(m.as_ref(), &ROWS_2).expect("digests");
        assert_eq!(g, GOLD_7, "{}: {g:#x?}", l.name());
        let m = loaded(&test_net(7, 4, Some(g)), l).expect("loads with GOLD");
        assert_eq!(m.info().gold, Some(GOLD_7));
        let r = check(m.as_ref(), &ROWS_2, &[]).expect("passes the kit");
        assert!(r.gold && r.rotations > 0 && r.batches == 2, "{r:?}");
    }
    let m = loaded(&test_net(7, 3, None), Level::SCALAR).expect("three seats");
    assert!(check(m.as_ref(), &ROWS_2, &[]).is_ok());
    assert_ne!(test_net(8, 4, None), test_net(7, 4, None));
}

#[test]
fn a_wrong_golden_digest_fails_the_kit() {
    let m = loaded(&test_net(7, 4, Some([GOLD_7[0], 1])), Level::SCALAR).expect("loads");
    let e = check(m.as_ref(), &ROWS_2, &[]).expect_err("fails");
    assert_eq!(e.check, Check::Gold);
}

/// `b` with its header changed by `f` (the layers kept), or its layers by
/// `g`.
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
fn each_malformed_net_is_refused_by_name() {
    let net = test_net(7, 4, None);
    let keep = |_: &mut Vec<(u8, u32, u32, Vec<u8>)>| {};
    let b = edit(
        &net,
        |i| (i.encoder, i.encoder_hash) = ("rows/1".into(), ROWS_1.hash()),
        keep,
    );
    let front = |f, e: &str| LoadError::Front {
        front: f,
        encoder: e.to_owned(),
    };
    assert_eq!(refusal(&b), front(1, "rows/1"));
    assert_eq!(
        refusal(&edit(&net, |i| i.front = 2, keep)),
        front(2, "rows/2")
    );
    let extra = HeadSpec {
        name: "clock".into(),
        shape: Shape::Seat,
        len: 4,
        unit: Unit::Count,
        norm: Norm::None,
    };
    let b = edit(&net, |i| i.heads.push(extra.clone()), keep);
    assert_eq!(refusal(&b), LoadError::Head("clock".into()));
    assert_eq!(
        refusal(&edit(&net, |i| drop(i.heads.remove(0)), keep)),
        LoadError::Head("value".into())
    );
    let b = edit(&net, |i| i.heads[0].len = 9, keep);
    assert_eq!(refusal(&b), LoadError::Head("value".into()));
    let b = edit(&net, |i| i.heads[1].len = 5, keep);
    assert_eq!(refusal(&b), LoadError::Head("policy".into()));
    let value_alone = edit(&net, |i| drop(i.heads.remove(1)), keep);
    assert!(
        loaded(&value_alone, Level::SCALAR).is_ok(),
        "the policy head is optional"
    );
    let seven = LoadError::Shape("mlp/1 has seven layers of its kinds and shapes");
    assert_eq!(refusal(&edit(&net, |_| {}, |l| drop(l.pop()))), seven);
    assert_eq!(refusal(&edit(&net, |_| {}, |l| l.swap(1, 2))), seven);
    let cut = |l: &mut Vec<(u8, u32, u32, Vec<u8>)>| _ = l[3].3.pop();
    let len = LoadError::Shape("a dense layer's length is not its shape's");
    assert_eq!(refusal(&edit(&net, |_| {}, cut)), len);
    let shift = |k: usize, v: u8| {
        move |l: &mut Vec<(u8, u32, u32, Vec<u8>)>| {
            let n = l[k].3.len();
            l[k].3[n - 4] = v;
        }
    };
    let zero = LoadError::Shape("a requant shift of 0");
    assert_eq!(refusal(&edit(&net, |_| {}, shift(2, 0))), zero);
    let soft = LoadError::Shape("a softmax shift past 24");
    assert_eq!(refusal(&edit(&net, |_| {}, shift(4, 25))), soft);
    let past = LoadError::Shape("a shift past 62");
    assert_eq!(refusal(&edit(&net, |_| {}, shift(1, 63))), past);
    let pools = |l: &mut Vec<(u8, u32, u32, Vec<u8>)>| l[0].3[0] = 32;
    let p = LoadError::Shape("the pool and context shifts");
    assert_eq!(refusal(&edit(&net, |_| {}, pools)), p);
    let bias = |l: &mut Vec<(u8, u32, u32, Vec<u8>)>| {
        let n = l[2].3.len();
        (l[2].3[n - 10], l[2].3[n - 9]) = (0xff, 0x7f);
    };
    assert_eq!(
        refusal(&edit(&net, |_| {}, bias)),
        LoadError::Shape("a bias past the i32 bound")
    );
}
