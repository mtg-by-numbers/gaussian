//! `mlp/1` in a `gxnet/2` file: its layers ([`SHAPES`]), the architecture
//! [`MlpArch`] that builds an [`Mlp`] from a checked file, and [`test_net`],
//! a seeded net for tests (never trained; trained nets live outside this
//! repository).
//!
//! `ARCH` is `mlp`, major 1, front end [`FRONT`]: front end 1 pins `rows/2`
//! by name and schema hash, so a net written against another encoder (or a
//! changed `rows/2`) is refused as `LoadError::Front`. Heads: `value` (per
//! seat, 1 to 8 cells, shares of the pot) and optionally `policy` (per
//! option, the option bound, logits); any other is refused by name. `LAYR`
//! holds seven layers, kind 0 to 6 in order: the pool and context shifts
//! (`k` 0, `n` 2: two `u32`), then the object, seat, trunk, value, option
//! and policy layers, each a [`Dense`] in its bytes ([`Dense::bytes`]).

use crate::file::{Arch, Layer, LoadError, Loaded, NetFile, Spec, write};
use crate::mlp::model::{HID, Layers, Mlp, OPT_IN, TRUNK_IN};
use crate::mlp::{Dense, Dims, EMB, ENCODER, FRONT, OBJ, SEAT_IN, Table};
use crate::model::{HeadSpec, ModelInfo, Norm, Shape, Unit, most};
use gx_encode::Schema;
use gx_encode::rows::ROWS_2;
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

impl Arch for MlpArch {
    fn name(&self) -> &'static str {
        NAME
    }

    fn major(&self) -> u16 {
        1
    }

    fn build(&self, net: NetFile<'_>, s: &Schema) -> Result<Loaded, LoadError> {
        let i = &net.info;
        if i.front != FRONT || s.name != ENCODER || s.hash() != ROWS_2.hash() {
            let encoder = i.encoder.clone();
            return Err(LoadError::Front {
                front: i.front,
                encoder,
            });
        }
        let (value, policy) = heads(i, s)?;
        let shape = |l: &Layer| (l.kind, l.k, l.n);
        if net.layers.len() != SHAPES.len() || net.layers.iter().map(shape).ne(SHAPES) {
            return Err(LoadError::Shape(
                "mlp/1 has seven layers of its kinds and shapes",
            ));
        }
        let data = |k: usize| net.data(&net.layers[k]);
        let dense = |k: usize| {
            let (_, ki, n) = SHAPES[k];
            Dense::read(data(k), ki as usize, n as usize).map_err(LoadError::Shape)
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
        let l = Layers {
            dims: Dims::V1,
            obj: dense(1)?,
            seat: dense(2)?,
            trunk: dense(3)?,
            value: dense(4)?,
            option: dense(5)?,
            policy: dense(6)?,
            cards: Table::default(),
            opts: Table::default(),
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
        Ok(Box::new(Mlp::new(net.info, l, value, policy, self.level)))
    }
}

/// Each dense layer's (multiplier, shift) in [`test_net`]: activations
/// spread over `0..=127` on real games rather than pinned at either end.
const TEST_QUANT: [(i32, u8); 6] = [(1, 8), (1, 8), (1, 8), (1, 11), (1, 9), (1, 0)];

/// A seeded `mlp/1` net over `rows/2` for `seats` seats with both heads:
/// weights from splitmix64 in `-64..=63`, biases in `-128..=127`, pool shift
/// 3, context shift 1, `gold` as its `GOLD` section. Its name is `test-SEED`.
pub fn test_net(seed: u64, seats: u8, gold: Option<[u64; 2]>) -> Vec<u8> {
    let mut x = seed;
    let mut draw = move || {
        x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    };
    let head = |name: &str, shape, len, unit, norm| HeadSpec {
        name: name.to_owned(),
        shape,
        len,
        unit,
        norm,
    };
    let info = ModelInfo {
        name: format!("test-{seed}"),
        arch: NAME.to_owned(),
        major: 1,
        front: FRONT,
        digest: 0,
        encoder: ENCODER.to_owned(),
        encoder_hash: ROWS_2.hash(),
        vocab: None,
        heads: vec![
            head("value", Shape::Seat, seats.into(), Unit::Pot, Norm::Shares),
            head(
                "policy",
                Shape::Option,
                most(ROWS_2.options.rows),
                Unit::Logit,
                Norm::None,
            ),
        ],
        exact: true,
        scratch: 0,
        gold,
    };
    let mut bytes = vec![
        [3u32, 1]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<u8>>(),
    ];
    for (&(_, k, n), (mult, shift)) in SHAPES[1..].iter().zip(TEST_QUANT) {
        let w: Vec<i8> = (0..k * n).map(|_| (draw() % 128) as i8 - 64).collect();
        let b: Vec<i32> = (0..n).map(|_| (draw() % 256) as i32 - 128).collect();
        bytes.push(Dense::bytes(&w, &b, mult, shift));
    }
    let layers: Vec<(u8, u32, u32, &[u8])> = SHAPES
        .iter()
        .zip(&bytes)
        .map(|(&(kind, k, n), b)| (kind, k, n, &b[..]))
        .collect();
    write(&Spec {
        info: &info,
        layers: &layers,
        extra: &[],
    })
}
