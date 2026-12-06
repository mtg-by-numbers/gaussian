//! The `gxnet/2` file and the one loader: a round trip, and every refusal
//! by name (blog 24 "The contract"; 22 "Net header").

gx_alloc::install!();

use gx_encode::rows::ROWS_1;
use gx_encode::{Registry, ResolveError, Schema};
use gx_infer::file::{
    Arch, Archs, FormatError, LoadError, Loaded, NetFile, Spec, fnv, load, write,
};
use gx_infer::model::{HeadSpec, Model, ModelInfo, Norm, Shape, Uniform, Unit};

fn info() -> ModelInfo {
    Uniform::new(4, &ROWS_1).info().clone()
}

fn file(i: &ModelInfo, extra: &[([u8; 4], bool, &[u8])]) -> Vec<u8> {
    write(&Spec {
        info: i,
        layers: &[],
        extra,
    })
}

fn try_load(b: &[u8]) -> Result<Loaded, LoadError> {
    load(b, &Registry::builtin(), &Archs::builtin())
}

fn refusal(b: &[u8]) -> LoadError {
    try_load(b).err().expect("refused")
}

/// Rewrites the digest after a test edits the bytes.
fn redigest(b: &mut [u8]) {
    let d = fnv(&b[24..]);
    b[16..24].copy_from_slice(&d.to_le_bytes());
}

fn at(b: &[u8], tag: &[u8]) -> usize {
    b.windows(tag.len()).position(|w| w == tag).expect("tag")
}

#[test]
fn a_uniform_file_loads_back_as_the_built_in_model() {
    let b = Uniform::file(4, &ROWS_1);
    assert_eq!(&b[..8], b"gxnet/2\0");
    assert_eq!(b.len() % 64, 0);
    let m = try_load(&b).expect("loads");
    assert_eq!(m.info(), Uniform::new(4, &ROWS_1).info());
    assert_ne!(Uniform::new(3, &ROWS_1).info().digest, m.info().digest);
}

#[test]
fn an_unknown_optional_section_is_skipped_and_a_critical_one_refused() {
    let b = file(&info(), &[(*b"NOTE", false, &[1, 2, 3])]);
    assert!(try_load(&b).is_ok());
    let b = file(&info(), &[(*b"NOTE", true, &[1, 2, 3])]);
    assert_eq!(
        refusal(&b),
        LoadError::Format(FormatError::Critical(*b"NOTE"))
    );
}

#[test]
fn the_fixed_part_refuses_by_name() {
    let good = Uniform::file(4, &ROWS_1);
    assert_eq!(refusal(&good[..20]), LoadError::Format(FormatError::Short));
    let mut b = good.clone();
    b[0] = b'G';
    assert_eq!(refusal(&b), LoadError::Format(FormatError::Magic));
    let mut b = good.clone();
    b[6] = b'1';
    assert_eq!(refusal(&b), LoadError::Format(FormatError::Major(1)));
    let mut b = good.clone();
    b[10] = 9;
    assert_eq!(refusal(&b), LoadError::Format(FormatError::Class(9)));
    let mut b = good.clone();
    b[12] = 65;
    assert_eq!(refusal(&b), LoadError::Format(FormatError::Data));
    let mut b = good.clone();
    let n = b.len();
    b[n - 1] ^= 1;
    assert!(matches!(refusal(&b), LoadError::Digest { .. }));
}

#[test]
fn the_sections_refuse_by_name() {
    let mut b = Uniform::file(4, &ROWS_1);
    let v = at(&b, b"VOC ");
    b[v..v + 4].copy_from_slice(b"voc ");
    b[v + 4] = 0; // not critical: skipped, so missing
    redigest(&mut b);
    assert_eq!(
        refusal(&b),
        LoadError::Format(FormatError::Missing(*b"VOC "))
    );
    let b = file(&info(), &[(*b"NAME", true, &[0, 0, 0, 0])]);
    assert_eq!(
        refusal(&b),
        LoadError::Format(FormatError::Duplicate(*b"NAME"))
    );
    let mut b = Uniform::file(4, &ROWS_1);
    let n = at(&b, b"NAME") + 10;
    b[n..n + 4].copy_from_slice(&1000u32.to_le_bytes());
    redigest(&mut b);
    assert_eq!(
        refusal(&b),
        LoadError::Format(FormatError::Malformed(*b"NAME"))
    );
}

#[test]
fn the_encoder_is_resolved_and_its_hash_required() {
    let mut i = info();
    i.encoder = "rows/9".to_owned();
    assert_eq!(
        refusal(&file(&i, &[])),
        LoadError::Encoder(ResolveError::Unknown)
    );
    let mut i = info();
    i.encoder_hash ^= 1;
    assert!(matches!(
        refusal(&file(&i, &[])),
        LoadError::Encoder(ResolveError::HashMismatch { .. })
    ));
}

#[test]
fn vocabulary_and_numeric_class_are_checked_by_name() {
    let mut i = info();
    i.vocab = Some(("cards/1".to_owned(), 7));
    i.exact = false;
    let m = try_load(&file(&i, &[])).expect("loads");
    let got = m.info();
    assert_eq!(got.check_vocab(Some(("cards/1", 7))), Ok(()));
    assert_eq!(got.check_vocab(Some(("cards/1", 8))), Err(LoadError::Vocab));
    assert_eq!(got.check_vocab(None), Err(LoadError::Vocab));
    assert_eq!(got.check_exact(), Err(LoadError::Inexact));
    assert_eq!(info().check_vocab(None), Ok(()));
    assert_eq!(info().check_exact(), Ok(()));
}

#[test]
fn an_unknown_architecture_or_major_is_refused() {
    let mut i = info();
    i.arch = "mlp".to_owned();
    assert_eq!(
        refusal(&file(&i, &[])),
        LoadError::Arch("mlp".to_owned(), 1)
    );
    let mut i = info();
    i.major = 2;
    assert_eq!(
        refusal(&file(&i, &[])),
        LoadError::Arch("uniform".to_owned(), 2)
    );
}

#[test]
fn layers_the_architecture_refuses_are_a_shape_error() {
    let i = info();
    let w = [0u8; 64];
    let b = write(&Spec {
        info: &i,
        layers: &[(1, 64, 16, &w)],
        extra: &[],
    });
    assert_eq!(
        refusal(&b),
        LoadError::Shape("a uniform model has no layers")
    );
    let mut b = b;
    let l = at(&b, b"LAYR") + 10 + 2 + 9;
    b[l] += 1; // the layer's offset, now unaligned
    redigest(&mut b);
    assert_eq!(
        refusal(&b),
        LoadError::Shape("a layer outside the data or unaligned")
    );
}

#[test]
fn a_head_is_refused_by_its_name() {
    let clock = HeadSpec {
        name: "clock".to_owned(),
        shape: Shape::Fixed,
        len: 4,
        unit: Unit::Count,
        norm: Norm::None,
    };
    let mut i = info();
    i.heads.push(clock.clone());
    assert_eq!(refusal(&file(&i, &[])), LoadError::Head("clock".to_owned()));
    let mut i = info();
    i.heads.push(i.heads[0].clone());
    assert_eq!(refusal(&file(&i, &[])), LoadError::Head("value".to_owned()));
    let mut i = info();
    i.heads = vec![clock];
    let mut b = file(&i, &[]);
    let h = at(&b, b"clock") + 5;
    b[h] = 9; // an unknown shape
    redigest(&mut b);
    assert_eq!(refusal(&b), LoadError::Head("clock".to_owned()));
}

/// A downstream architecture: registered into the value it is handed.
struct Mine;

impl Arch for Mine {
    fn name(&self) -> &'static str {
        "mine"
    }
    fn major(&self) -> u16 {
        3
    }
    fn build(&self, mut net: NetFile<'_>, s: &Schema) -> Result<Loaded, LoadError> {
        net.info.arch = "uniform".to_owned();
        net.info.major = 1;
        Ok(Box::new(
            Uniform::from_info(net.info, s).map_err(LoadError::Head)?,
        ))
    }
}

#[test]
fn a_downstream_architecture_registers_and_loads() {
    let mut archs = Archs::builtin();
    archs.register(Box::new(Mine)).ok().expect("registers");
    assert!(archs.register(Box::new(Mine)).is_err(), "twice is refused");
    let mut i = info();
    i.arch = "mine".to_owned();
    i.major = 3;
    let m = load(&file(&i, &[]), &Registry::builtin(), &archs).expect("loads");
    assert_eq!(m.info().heads, info().heads);
}

#[test]
fn golden_digests_round_trip_in_an_optional_section() {
    let mut i = info();
    i.gold = Some([1, 2]);
    let m = try_load(&file(&i, &[])).expect("loads");
    assert_eq!(m.info().gold, Some([1, 2]));
    assert_eq!(
        try_load(&file(&info(), &[])).expect("loads").info().gold,
        None
    );
    let bad = |body: &[u8]| refusal(&file(&info(), &[(*b"GOLD", false, body)]));
    let malformed = LoadError::Format(FormatError::Malformed(*b"GOLD"));
    assert_eq!(bad(&[3, 0]), malformed);
    assert_eq!(bad(&[2, 0, 1]), malformed);
    let dup = refusal(&file(&i, &[(*b"GOLD", false, &[2, 0])]));
    assert_eq!(dup, LoadError::Format(FormatError::Duplicate(*b"GOLD")));
}
