//! `mlp/1` in a `gxnet/2` file: its layers ([`SHAPES`]), the architecture
//! [`MlpArch`] that builds an [`Mlp`] from a checked file, and [`test_net`],
//! a seeded net for tests (never trained; trained nets live outside this
//! repository).
//!
//! `ARCH` is `mlp`, major 1, front end [`FRONT`](crate::mlp::FRONT): front end 1 pins `rows/2`
//! by name and schema hash, so a net written against another encoder (or a
//! changed `rows/2`) is refused as `LoadError::Front`. Heads: `value` (per
//! seat, 1 to 8 cells, shares of the pot) and optionally `policy` (per
//! option, the option bound, logits); any other is refused by name. `LAYR`
//! holds seven layers, kind 0 to 6 in order: the pool and context shifts
//! (`k` 0, `n` 2: two `u32`), then the object, seat, trunk, value, option
//! and policy layers, each a [`Dense`] in its bytes ([`Dense::bytes`]).
//!
//! Major 2 ([`Mlp2Arch`]) is the same seven kinds at the widths its layers
//! give ([`Dims`]), then kinds 7 and 8, the objects' and the options' card
//! tables (`k` rows, `n` columns, a [`Table`] in its bytes; `k` 0 is none).
//! With a table the net reads `rows/4` through front end [`FRONT_KEYED`],
//! without one `rows/2` through front end 1.
//!
//! [`FRONT_KEYED`]: crate::mlp::dims::FRONT_KEYED

use crate::file::{Arch, Layer, LoadError, Loaded, NetFile, Spec, write};
use crate::mlp::dims::{Dims, Table};
use crate::mlp::model::{HID, Layers, Mlp, OPT_IN, TRUNK_IN};
use crate::mlp::{Dense, EMB, FRONT, OBJ, SEAT_IN};
use crate::model::{HeadSpec, ModelInfo, Norm, Shape, Unit, most};
use gx_encode::Schema;
use gx_simd::Level;

/// The architecture's registry name.
pub const NAME: &str = "mlp";

/// Each layer's (kind, `k`, `n`), in `LAYR` order.
pub const SHAPES: [(u8, u32, u32); 7] = [
    (0, 0, 2),
    (1, OBJ as u32, EMB as u32),
    (2, SEAT_IN as u32, HID as u32),
    (3, TRUNK_IN as u32, HID as u32),
    (4, HID as u32, 1),
    (5, OPT_IN as u32, HID as u32),
    (6, HID as u32, 1),
];

/// `mlp/1`, its models run at `level`: register it into the `Archs` a driver
/// loads with.
pub struct MlpArch {
    /// The kernels' level, detected once by the driver.
    pub level: Level,
}

/// The `value` head's index and the `policy` head's, if any.
fn heads(info: &ModelInfo, s: &Schema) -> Result<(usize, Option<usize>), LoadError> {
    let (mut value, mut policy) = (None, None);
    for (i, h) in info.heads.iter().enumerate() {
        let k = (h.shape, h.unit, h.norm);
        match h.name.as_str() {
            "value" if k == (Shape::Seat, Unit::Pot, Norm::Shares) && h.len <= 8 => value = Some(i),
            "policy"
                if k == (Shape::Option, Unit::Logit, Norm::None)
                    && h.len == most(s.options.rows) =>
            {
                policy = Some(i)
            }
            _ => return Err(LoadError::Head(h.name.clone())),
        }
    }
    Ok((
        value.ok_or_else(|| LoadError::Head("value".to_owned()))?,
        policy,
    ))
}

/// `mlp/2`, its models run at `level`.
pub struct Mlp2Arch {
    /// The kernels' level, detected once by the driver.
    pub level: Level,
}

/// `d`'s layers in a major 2 file: each (kind, `k`, `n`), in `LAYR` order.
pub fn shapes_of(d: &Dims) -> Vec<(u8, u32, u32)> {
    let sizes = [(0, 2)].into_iter().chain(d.dense()).chain(d.tables());
    (0u8..)
        .zip(sizes)
        .map(|(kind, (k, n))| (kind, k as u32, n as u32))
        .collect()
}

/// A major 2 file's widths and table rows, its layer table held to them.
pub fn dims_of(layers: &[Layer]) -> Result<Dims, LoadError> {
    let wrong = LoadError::Shape("mlp/2 has nine layers of its kinds and shapes");
    let [_, obj, seat, _, _, _, _, cards, opts] = layers else {
        return Err(wrong);
    };
    let d = Dims {
        emb: obj.n as usize,
        hid: seat.n as usize,
        cards: cards.k as usize,
        opts: opts.k as usize,
    };
    d.check().map_err(LoadError::Shape)?;
    let shape = |l: &Layer| (l.kind, l.k, l.n);
    if layers.iter().map(shape).ne(shapes_of(&d)) {
        return Err(wrong);
    }
    Ok(d)
}

/// The model `net` describes at widths `d`, its layer table checked already.
fn build(net: NetFile<'_>, s: &Schema, d: Dims, level: Level) -> Result<Loaded, LoadError> {
    let i = &net.info;
    let reads = d.schema();
    if i.front != d.front() || s.name != reads.name || s.hash() != reads.hash() {
        let encoder = i.encoder.clone();
        return Err(LoadError::Front {
            front: i.front,
            encoder,
        });
    }
    let (value, policy) = heads(i, s)?;
    let data = |k: usize| net.data(&net.layers[k]);
    let dense = |k: usize| {
        let (ki, n) = d.dense()[k - 1];
        Dense::read(data(k), ki, n).map_err(LoadError::Shape)
    };
    let table = |t: usize, feeds: &Dense| {
        let (rows, width) = d.tables()[t];
        if rows == 0 {
            return Ok(Table::default());
        }
        let t = Table::read(data(7 + t), rows, width).map_err(LoadError::Shape)?;
        t.fits(feeds.k, &feeds.bias).map_err(LoadError::Shape)?;
        Ok(t)
    };
    let shifts: Vec<u32> = data(0)
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect();
    let (pool, ctx) = match shifts[..] {
        [p, c] if data(0).len() == 8 && p < 32 && c < 32 => (p as u8, c as u8),
        _ => return Err(LoadError::Shape("the pool and context shifts")),
    };
    let (obj, option) = (dense(1)?, dense(5)?);
    let l = Layers {
        dims: d,
        cards: table(0, &obj)?,
        opts: table(1, &option)?,
        obj,
        seat: dense(2)?,
        trunk: dense(3)?,
        value: dense(4)?,
        option,
        policy: dense(6)?,
        pool,
        ctx,
    };
    if [&l.obj, &l.seat, &l.trunk, &l.option]
        .iter()
        .any(|d| d.shift == 0)
    {
        return Err(LoadError::Shape("a requant shift of 0"));
    }
    if l.value.shift > 24 {
        return Err(LoadError::Shape("a softmax shift past 24"));
    }
    if l.policy.shift > 24 {
        return Err(LoadError::Shape("a policy shift past 24"));
    }
    Ok(Box::new(Mlp::new(net.info, l, value, policy, level)))
}

impl Arch for MlpArch {
    fn name(&self) -> &'static str {
        NAME
    }

    fn major(&self) -> u16 {
        1
    }

    fn build(&self, net: NetFile<'_>, s: &Schema) -> Result<Loaded, LoadError> {
        let shape = |l: &Layer| (l.kind, l.k, l.n);
        let fits = net.layers.iter().map(shape).eq(SHAPES);
        if !fits && net.info.front == FRONT && s.name == Dims::V1.schema().name {
            heads(&net.info, s)?;
            return Err(LoadError::Shape(
                "mlp/1 has seven layers of its kinds and shapes",
            ));
        }
        build(net, s, Dims::V1, self.level)
    }
}

impl Arch for Mlp2Arch {
    fn name(&self) -> &'static str {
        NAME
    }

    fn major(&self) -> u16 {
        2
    }

    fn build(&self, net: NetFile<'_>, s: &Schema) -> Result<Loaded, LoadError> {
        let d = dims_of(&net.layers)?;
        build(net, s, d, self.level)
    }
}

/// The header of an `mlp` net of widths `d` named `name` with a value head
/// over `seats` seats and a policy head: major 1 at [`Dims::V1`], else 2.
pub fn header(d: &Dims, name: &str, seats: u8, gold: Option<[u64; 2]>) -> ModelInfo {
    let head = |name: &str, shape, len, unit, norm| HeadSpec {
        name: name.to_owned(),
        shape,
        len,
        unit,
        norm,
    };
    let s = d.schema();
    let options = most(s.options.rows);
    ModelInfo {
        name: name.to_owned(),
        arch: NAME.to_owned(),
        major: if *d == Dims::V1 { 1 } else { 2 },
        front: d.front(),
        digest: 0,
        encoder: s.name.to_owned(),
        encoder_hash: s.hash(),
        vocab: None,
        heads: vec![
            head("value", Shape::Seat, seats.into(), Unit::Pot, Norm::Shares),
            head("policy", Shape::Option, options, Unit::Logit, Norm::None),
        ],
        exact: true,
        scratch: 0,
        scratch_bytes: 0,
        gold,
    }
}

/// The net file of header `info` (major 1 or 2) and widths `d`, its layers'
/// bytes in `LAYR` order: the shifts, six dense layers, and in major 2 the
/// two tables.
pub fn file(info: &ModelInfo, d: &Dims, bytes: &[Vec<u8>]) -> Vec<u8> {
    let shapes = shapes_of(d);
    let layers: Vec<(u8, u32, u32, &[u8])> = shapes[..if info.major == 1 { 7 } else { 9 }]
        .iter()
        .zip(bytes)
        .map(|(&(kind, k, n), b)| (kind, k, n, &b[..]))
        .collect();
    write(&Spec {
        info,
        layers: &layers,
        extra: &[],
    })
}

/// Each dense layer's (multiplier, shift) in [`test_net`]: activations
/// spread over `0..=127` on real games rather than pinned at either end.
const TEST_QUANT: [(i32, u8); 6] = [(1, 8), (1, 8), (1, 8), (1, 11), (1, 9), (1, 0)];

/// A seeded `mlp/1` net over `rows/2` for `seats` seats with both heads:
/// weights from splitmix64 in `-64..=63`, biases in `-128..=127`, pool shift
/// 3, context shift 1, `gold` as its `GOLD` section. Its name is `test-SEED`.
pub fn test_net(seed: u64, seats: u8, gold: Option<[u64; 2]>) -> Vec<u8> {
    test_net_dims(seed, seats, Dims::V1, gold)
}

/// [`test_net`] at widths `d` (`mlp/2` unless [`Dims::V1`]): after the dense
/// layers, each table's weights in `-64..=63`, its multiplier 64.
pub fn test_net_dims(seed: u64, seats: u8, d: Dims, gold: Option<[u64; 2]>) -> Vec<u8> {
    let mut x = seed;
    let mut draw = move || {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    let info = header(&d, &format!("test-{seed}"), seats, gold);
    let mut bytes = vec![
        [3u32, 1]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<u8>>(),
    ];
    for (&(k, n), (mult, shift)) in d.dense().iter().zip(TEST_QUANT) {
        let w: Vec<i8> = (0..k * n).map(|_| (draw() % 128) as i8 - 64).collect();
        let b: Vec<i32> = (0..n).map(|_| (draw() % 256) as i32 - 128).collect();
        bytes.push(Dense::bytes(&w, &b, mult, shift));
    }
    for (rows, width) in d.tables() {
        let w: Vec<i8> = (0..rows * width)
            .map(|_| (draw() % 128) as i8 - 64)
            .collect();
        bytes.push(Table::bytes(&w, 64));
    }
    file(&info, &d, &bytes)
}
