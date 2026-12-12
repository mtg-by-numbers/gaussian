//! Warm start: the float checkpoint written beside each export, and the
//! weights a fit starts from (`gx-train fit --init FILE`).
//!
//! Design: the nets plan's trainer section and article 34 section 6 ("the
//! loop trains net k+1 from net k"); module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! **Why a float checkpoint.** A `gxnet/2` file holds each weight rounded to
//! `i8`, so a fit started from it starts from the rounded net, not the one
//! that was trained. `fit` writes `<name>.gxtw` beside each export: the float
//! weights to the bit, under a header that names what they fit. A warm start
//! from it continues the trained weights exactly; one from the `gxnet/2` file
//! starts from its dequantised weights (`q s` and `bias s / 127`, the same
//! `Quant::deq` the trainer's backward pass reads). Adam's moments are not
//! kept: a warm start's optimiser starts fresh, so a fit from a checkpoint is
//! a function of the corpus, the settings and the checkpoint's bytes.
//!
//! **`gxtw/1`**, little-endian; a string is a `u32` length and its UTF-8:
//!
//! ```text
//! magic     8 bytes  "gxtw/1\0\0"
//! arch      string   "mlp", then u16 major (1) and u32 front end (1)
//! encoder   string   "rows/2", then u64 its schema hash
//! seats     u8       the value head's seat rows (1 to 8)
//! shifts    2 x u8   the pool and context shifts (`net::Config`)
//! layers    u16 (6), then each layer's u32 k and u32 n, in `Layer` order
//! count     u32      parameters (`param::LEN`)
//! digest    u64      `Params::digest` of the weights below
//! weights   count x f32 bits, `Params::data` order
//! trailer   u64      FNV-1a 64 of every byte before it
//! ```
//!
//! An `mlp/2` checkpoint is the same with major 2, the front end and encoder
//! its net reads, and 8 layers: the two card tables (`k` rows, `n` columns)
//! after the six, their rows after the dense weights.
//!
//! [`read`] refuses each mismatch by name ([`InitError`]): another format, a
//! torn or corrupt file, another architecture, front end, encoder or layer
//! shape, and a digest that is not its weights'. [`load`] reads either file
//! (by its magic) and refuses one of other seats, shifts or widths than the
//! fit's. One step up is taken: a net without card tables starts a fit of the
//! same widths with them, its tables at zero, so it starts as the same
//! function.

use crate::net::Config;
use crate::param::{Layer, Params};
use crate::quant::table_step;
use core::f64::consts::LN_2;
use gx_encode::Registry;
use gx_infer::file;
use gx_infer::mlp::Dims;
use gx_infer::mlp::net::{NAME, dims_of, header};
use gx_infer::model::Shape;

/// A checkpoint's first bytes.
pub const MAGIC: &[u8; 8] = b"gxtw/1\0\0";

/// A `gxnet` file's first bytes (its major follows; the loader checks it).
const NET_MAGIC: &[u8; 6] = b"gxnet/";

/// The largest size of a quantised weight.
const WMAX: f64 = 127.0;

/// Why an init was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InitError {
    /// Neither a `gxtw/1` checkpoint nor a `gxnet/2` file.
    Format,
    /// The file ends early, or carries bytes past its trailer.
    Torn,
    /// The trailer is not the bytes' FNV-1a 64.
    Trailer,
    /// Another architecture than `mlp/1` or `mlp/2`, or a front end that is not
    /// its widths'.
    Arch {
        /// Its name.
        name: String,
        /// Its major.
        major: u16,
        /// Its front end.
        front: u32,
    },
    /// Another encoder or schema hash than the net's widths read.
    Encoder {
        /// Its name.
        name: String,
        /// Its schema hash.
        hash: u64,
    },
    /// Layers of no `mlp` net's shapes.
    Shape,
    /// Other widths or tables than the fit's.
    Dims {
        /// The file's.
        file: Dims,
        /// The fit's.
        fit: Dims,
    },
    /// The digest is not its weights'.
    Digest {
        /// The header's.
        file: u64,
        /// The weights'.
        weights: u64,
    },
    /// A value head of other seats than the corpus's.
    Seats {
        /// The file's.
        file: u8,
        /// The corpus's.
        corpus: u8,
    },
    /// Other pool or context shifts than the fit's.
    Shifts {
        /// The file's (pool, context).
        file: (u8, u8),
        /// The fit's.
        fit: (u8, u8),
    },
    /// A `gxnet/2` file the one loader refuses, with its reason.
    Net(String),
    /// A weight that is NaN or infinite.
    NonFinite,
}

impl core::fmt::Display for InitError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            InitError::Format => write!(f, "not a gxtw/1 checkpoint or a gxnet/2 file"),
            InitError::Torn => write!(f, "a torn checkpoint"),
            InitError::Trailer => write!(f, "a checkpoint whose trailer is not its bytes'"),
            InitError::Arch { name, major, front } => write!(
                f,
                "another architecture: {name}/{major} front end {front}, not an {NAME} net's"
            ),
            InitError::Encoder { name, hash } => {
                write!(f, "another encoder: {name} {hash:#018x}, not the net's")
            }
            InitError::Shape => write!(f, "layers of no {NAME} net's shapes"),
            InitError::Dims { file, fit } => {
                write!(f, "widths and tables {file:?}, the fit's are {fit:?}")
            }
            InitError::Digest { file, weights } => write!(
                f,
                "a digest {file:#018x} that is not its weights' {weights:#018x}"
            ),
            InitError::Seats { file, corpus } => {
                write!(f, "a net of {file} seats for a corpus of {corpus} seats")
            }
            InitError::Shifts { file, fit } => {
                write!(f, "pool and context shifts {file:?}, the fit's are {fit:?}")
            }
            InitError::Net(why) => write!(f, "a gxnet/2 file refused: {why}"),
            InitError::NonFinite => write!(f, "a weight that is NaN or infinite"),
        }
    }
}

impl std::error::Error for InitError {}

/// A warm start's weights and what they fit.
#[derive(Clone, Debug, PartialEq)]
pub struct Checkpoint {
    /// The float weights.
    pub params: Params,
    /// The value head's seat rows.
    pub seats: u8,
    /// The pool and context shifts.
    pub shifts: (u8, u8),
}

fn put_str(b: &mut Vec<u8>, s: &str) {
    b.extend_from_slice(&(s.len() as u32).to_le_bytes());
    b.extend_from_slice(s.as_bytes());
}

/// The (`k`, `n`) of each layer a checkpoint of widths `d` lists.
fn shapes(d: &Dims, major: u16) -> Vec<(usize, usize)> {
    let tables = d.tables().into_iter().take(if major == 1 { 0 } else { 2 });
    d.dense().into_iter().chain(tables).collect()
}

/// `p`'s checkpoint, for a net of `seats` seats under `c`'s shifts.
pub fn write(p: &Params, c: &Config, seats: u8) -> Vec<u8> {
    let h = header(&p.dims, NAME, seats, None);
    let mut b = MAGIC.to_vec();
    put_str(&mut b, NAME);
    b.extend_from_slice(&h.major.to_le_bytes());
    b.extend_from_slice(&h.front.to_le_bytes());
    put_str(&mut b, &h.encoder);
    b.extend_from_slice(&h.encoder_hash.to_le_bytes());
    b.extend_from_slice(&[seats, c.pool, c.ctx]);
    let shapes = shapes(&p.dims, h.major);
    b.extend_from_slice(&(shapes.len() as u16).to_le_bytes());
    for &(k, n) in &shapes {
        b.extend_from_slice(&(k as u32).to_le_bytes());
        b.extend_from_slice(&(n as u32).to_le_bytes());
    }
    b.extend_from_slice(&(p.data.len() as u32).to_le_bytes());
    b.extend_from_slice(&p.digest().to_le_bytes());
    p.data
        .iter()
        .for_each(|v| b.extend_from_slice(&v.to_bits().to_le_bytes()));
    let t = file::fnv(&b);
    b.extend_from_slice(&t.to_le_bytes());
    b
}

/// A reader over a checkpoint's bytes.
struct Rd<'a>(&'a [u8]);

impl Rd<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], InitError> {
        if self.0.len() < n {
            return Err(InitError::Torn);
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }
    fn arr<const N: usize>(&mut self) -> Result<[u8; N], InitError> {
        let mut a = [0; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, InitError> {
        Ok(self.arr::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, InitError> {
        self.arr().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Result<u32, InitError> {
        self.arr().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Result<u64, InitError> {
        self.arr().map(u64::from_le_bytes)
    }
    fn str(&mut self) -> Result<String, InitError> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| InitError::Format)
    }
}

/// The checkpoint in `b`, each mismatch refused by name.
pub fn read(b: &[u8]) -> Result<Checkpoint, InitError> {
    if b.get(..8) != Some(&MAGIC[..]) {
        return Err(InitError::Format);
    }
    if b.len() < 16 {
        return Err(InitError::Torn);
    }
    let body = b.len() - 8;
    let trailer = u64::from_le_bytes(b[body..].try_into().map_err(|_| InitError::Torn)?);
    if file::fnv(&b[..body]) != trailer {
        return Err(InitError::Trailer);
    }
    let mut r = Rd(&b[8..body]);
    let (name, major, front) = (r.str()?, r.u16()?, r.u32()?);
    let (encoder, hash) = (r.str()?, r.u64()?);
    let (seats, pool, ctx) = (r.u8()?, r.u8()?, r.u8()?);
    let n = usize::from(r.u16()?);
    if name != NAME || ![1, 2].contains(&major) {
        return Err(InitError::Arch { name, major, front });
    }
    let mut listed = Vec::new();
    for _ in 0..n {
        listed.push((r.u32()? as usize, r.u32()? as usize));
    }
    let dims = match (major, &listed[..]) {
        (1, _) => Dims::V1,
        (_, &[(_, emb), (_, hid), _, _, _, _, (cards, _), (opts, _)]) => Dims {
            emb,
            hid,
            cards,
            opts,
        },
        _ => return Err(InitError::Shape),
    };
    if dims.check().is_err() || listed != shapes(&dims, major) {
        return Err(InitError::Shape);
    }
    if front != dims.front() {
        return Err(InitError::Arch { name, major, front });
    }
    let reads = dims.schema();
    if (encoder.as_str(), hash) != (reads.name, reads.hash()) {
        return Err(InitError::Encoder {
            name: encoder,
            hash,
        });
    }
    let len = r.u32()? as usize;
    if len != dims.params() {
        return Err(InitError::Shape);
    }
    let digest = r.u64()?;
    let mut data = Vec::with_capacity(len);
    for _ in 0..len {
        data.push(f32::from_bits(r.u32()?));
    }
    if !r.0.is_empty() {
        return Err(InitError::Torn);
    }
    let params = Params { dims, data };
    if params.digest() != digest {
        return Err(InitError::Digest {
            file: digest,
            weights: params.digest(),
        });
    }
    crate::finite("weights", &params.data).map_err(|_| InitError::NonFinite)?;
    Ok(Checkpoint {
        params,
        seats,
        shifts: (pool, ctx),
    })
}

/// The `gxnet/2` `mlp` file `b`'s weights, dequantised: each layer's
/// `i8` weights times its scale `s` and its biases times `s / 127`, where
/// `s` is `mult / 2^shift` for a clamped layer and `127 ln 2 / 2^shift` for
/// a logit layer (`quant`'s rule), and a card table's by
/// [`table_step`]. Loaded through the one loader first, so
/// every refusal of a net file is its.
pub fn from_net(b: &[u8]) -> Result<Checkpoint, InitError> {
    crate::export::load(b, gx_simd::Level::SCALAR).map_err(|e| InitError::Net(e.to_string()))?;
    let reg = Registry::builtin();
    let (net, _) = file::read(b, &reg).map_err(|e| InitError::Net(format!("{e:?}")))?;
    let i = &net.info;
    let dims = match (i.arch.as_str(), i.major) {
        (NAME, 1) => Dims::V1,
        (NAME, 2) => dims_of(&net.layers).map_err(|e| InitError::Net(format!("{e:?}")))?,
        _ => {
            return Err(InitError::Arch {
                name: i.arch.clone(),
                major: i.major,
                front: i.front,
            });
        }
    };
    let seats = i
        .heads
        .iter()
        .find(|h| h.shape == Shape::Seat)
        .map_or(0, |h| h.len as u8);
    let shifts = net.data(&net.layers[0]);
    let word = |j: usize| shifts.get(4 * j..4 * j + 4).map(|w| w[0]).unwrap_or(0);
    let mut p = Params::zeros_of(dims);
    let mut scales = [0.0; 6];
    for (li, (l, (k, n))) in net.layers[1..].iter().zip(dims.dense()).enumerate() {
        let d = net.data(l);
        if d.len() != n * k + 4 * n + 8 {
            return Err(InitError::Shape);
        }
        let int = |at: usize| i32::from_le_bytes([d[at], d[at + 1], d[at + 2], d[at + 3]]);
        let (mult, shift) = (int(n * k + 4 * n), int(n * k + 4 * n + 4));
        let two = f64::from_bits((1023 + shift.clamp(0, 62) as u64) << 52);
        let s = if li == Layer::Value as usize || li == Layer::Policy as usize {
            WMAX * LN_2 / two
        } else {
            f64::from(mult) / two
        };
        scales[li] = s;
        let (w, bias) = p.layer_mut(LAYER_ORDER[li]);
        w.iter_mut()
            .zip(&d[..n * k])
            .for_each(|(v, &q)| *v = (f64::from(q as i8) * s) as f32);
        bias.iter_mut()
            .enumerate()
            .for_each(|(j, v)| *v = (f64::from(int(n * k + 4 * j)) * s / WMAX) as f32);
    }
    for (t, l) in net.layers.iter().skip(7).enumerate() {
        let fed = [Layer::Obj, Layer::Option][t];
        if let Some((w, mult)) = net.data(l).split_last_chunk::<4>() {
            let step = table_step(i32::from_le_bytes(*mult), scales[fed as usize]);
            let rows = p.table_mut(t).iter_mut().zip(w);
            rows.for_each(|(v, &q)| *v = (f64::from(q as i8) * step) as f32);
        }
    }
    Ok(Checkpoint {
        params: p,
        seats,
        shifts: (word(0), word(1)),
    })
}

/// [`Layer`] by index.
const LAYER_ORDER: [Layer; 6] = [
    Layer::Obj,
    Layer::Seat,
    Layer::Trunk,
    Layer::Value,
    Layer::Option,
    Layer::Policy,
];

/// The init in `b`, a `gxtw/1` checkpoint or a `gxnet/2` file by its magic,
/// for a fit of `seats` seats and widths `dims` under `c`: refused by name
/// when it is neither, fails its own checks, or was fitted for other seats,
/// shifts or widths (but for the card tables it lacks: module doc).
pub fn load(b: &[u8], seats: u8, dims: Dims, c: &Config) -> Result<Params, InitError> {
    let ck = match b.get(..8) {
        Some(m) if m == MAGIC => read(b)?,
        Some(m) if m.starts_with(NET_MAGIC) => from_net(b)?,
        _ => return Err(InitError::Format),
    };
    if ck.seats != seats {
        return Err(InitError::Seats {
            file: ck.seats,
            corpus: seats,
        });
    }
    if ck.shifts != (c.pool, c.ctx) {
        return Err(InitError::Shifts {
            file: ck.shifts,
            fit: (c.pool, c.ctx),
        });
    }
    let file = ck.params.dims;
    if file == dims {
        return Ok(ck.params);
    }
    let plain = Dims {
        cards: 0,
        opts: 0,
        ..dims
    };
    if file != plain {
        return Err(InitError::Dims { file, fit: dims });
    }
    let mut p = Params::zeros_of(dims);
    p.data[..ck.params.data.len()].copy_from_slice(&ck.params.data);
    Ok(p)
}
