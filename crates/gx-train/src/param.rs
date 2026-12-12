//! The parameter store: an `mlp` net's six dense layers, then `mlp/2`'s two
//! card tables, in one flat `f32` vector, the same layout for weights, gradients and an optimiser's moments.
//!
//! Design: the nets plan's trainer section; module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Layer `l` ([`Layer`], in [`LAYERS`] order) holds `n * k` weights, output
//! by input (row `j` is output `j`'s weights, the layout of
//! `gx_simd::f32::gemm`), then `n` biases. One vector makes an optimiser's
//! step, a shard's reduction and the digest one pass each.

use crate::quant::POLICY_MAX;
use gx_infer::mlp::Dims;

/// A dense layer of `mlp/1`, in the order of `gx-infer`'s `LAYR` section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// An object's features to its embedding.
    Obj,
    /// A seat row's input to its hidden row.
    Seat,
    /// Hidden row and context to the trunk output.
    Trunk,
    /// Trunk output to a value logit.
    Value,
    /// An option row's input to its hidden row.
    Option,
    /// An option's hidden row to its logit.
    Policy,
}

/// Each of `mlp/1`'s layers' (`k` inputs, `n` outputs), in [`Layer`] order.
pub const LAYERS: [(usize, usize); 6] = Dims::V1.dense();

/// Where layer `i` of a net of widths `d` starts in the vector.
const fn start(d: &Dims, i: usize) -> usize {
    let (layers, mut at, mut j) = (d.dense(), 0, 0);
    while j < i {
        at += layers[j].1 * (layers[j].0 + 1);
        j += 1;
    }
    at
}

/// The policy layer's widest initial weight: three quarters of
/// [`POLICY_MAX`], where Glorot's 0.30 for its 64 inputs would clip four
/// in ten weights at the start.
pub const POLICY_INIT: f64 = 0.75 * POLICY_MAX;

/// `mlp/1`'s parameters in all.
pub const LEN: usize = start(&Dims::V1, LAYERS.len());

/// One value per parameter: weights, a gradient or a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// The net's widths and table rows.
    pub dims: Dims,
    /// Every layer's weights then biases, in [`Layer`] order, then the
    /// objects' table and the options', row by row.
    pub data: Vec<f32>,
}

/// Sets `d` from the trainer's `--width EMB,HID` or `--card-rows N[,M]` (`M`
/// defaults to `N / 4`): each flag leaves the other's part alone.
pub fn set_dims(d: &mut Dims, f: &str, v: &str) -> Result<(), String> {
    let x: Result<Vec<usize>, _> = v.split(',').map(str::parse).collect();
    let x = x.map_err(|_| format!("{f}: not a number: {v}"))?;
    match (f, &x[..]) {
        ("--width", &[emb, hid]) => (d.emb, d.hid) = (emb, hid),
        ("--card-rows", &[n]) => (d.cards, d.opts) = (n, n / 4),
        ("--card-rows", &[n, m]) => (d.cards, d.opts) = (n, m),
        _ => return Err(format!("{f}: {v}: wrong count of numbers")),
    }
    d.check().map_err(|e| format!("{f} {v}: {e}"))
}

/// The next splitmix64 draw.
fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A uniform draw in `[0, 1)` with 24 bits: exact in `f32`.
fn unit(x: &mut u64) -> f32 {
    (splitmix(x) >> 40) as f32 * (1.0 / 16_777_216.0)
}

impl Params {
    /// `mlp/1`'s parameters, every value zero.
    pub fn zeros() -> Params {
        Params::zeros_of(Dims::V1)
    }

    /// Those of a net of widths `dims`, every value zero.
    pub fn zeros_of(dims: Dims) -> Params {
        Params {
            dims,
            data: vec![0.0; dims.params()],
        }
    }

    /// `mlp/1`'s seeded weights ([`Params::init_of`]).
    pub fn init(seed: u64) -> Params {
        Params::init_of(Dims::V1, seed)
    }

    /// Seeded weights: layer by layer, each weight uniform in `[-a, a)`, `a =
    /// sqrt(6 / (k + n))` (Glorot; for the policy layer at most
    /// [`POLICY_INIT`], so no initial weight clips at its fixed scale), then
    /// each bias uniform in `[0, 0.1)` so a clamped unit starts open; one
    /// splitmix64 stream from `seed`. The card tables start at zero.
    pub fn init_of(dims: Dims, seed: u64) -> Params {
        let mut x = seed;
        let mut p = Params::zeros_of(dims);
        for (i, &(k, n)) in dims.dense().iter().enumerate() {
            let mut a = (6.0 / (k + n) as f64).sqrt();
            if i == Layer::Policy as usize {
                a = a.min(POLICY_INIT);
            }
            let a = a as f32;
            let (w, b) = p.data[start(&dims, i)..start(&dims, i + 1)].split_at_mut(n * k);
            w.iter_mut()
                .for_each(|v| *v = (unit(&mut x) * 2.0 - 1.0) * a);
            b.iter_mut().for_each(|v| *v = unit(&mut x) * 0.1);
        }
        p
    }

    /// Layer `l`'s weights and biases.
    pub fn layer(&self, l: Layer) -> (&[f32], &[f32]) {
        let (d, i) = (self.dims, l as usize);
        let (k, n) = d.dense()[i];
        self.data[start(&d, i)..start(&d, i + 1)].split_at(n * k)
    }

    /// Layer `l`'s weights and biases, to change.
    pub fn layer_mut(&mut self, l: Layer) -> (&mut [f32], &mut [f32]) {
        let (d, i) = (self.dims, l as usize);
        let (k, n) = d.dense()[i];
        self.data[start(&d, i)..start(&d, i + 1)].split_at_mut(n * k)
    }

    /// The dense layers' values: the tables start here.
    pub fn dense_len(&self) -> usize {
        start(&self.dims, LAYERS.len())
    }

    /// Where table `t` (`crate::cards`) starts.
    pub fn table_at(&self, t: usize) -> usize {
        let before = self.dims.tables().into_iter().take(t);
        self.dense_len() + before.map(|(r, w)| r * w).sum::<usize>()
    }

    /// Table `t`'s rows.
    pub fn table(&self, t: usize) -> &[f32] {
        let (rows, w) = self.dims.tables()[t];
        &self.data[self.table_at(t)..][..rows * w]
    }

    /// Table `t`'s rows, to change.
    pub fn table_mut(&mut self, t: usize) -> &mut [f32] {
        let ((rows, w), at) = (self.dims.tables()[t], self.table_at(t));
        &mut self.data[at..][..rows * w]
    }

    /// FNV-1a 64 over every value's bits, little-endian: equal digests, equal
    /// weights to the bit.
    pub fn digest(&self) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in self.data.iter().flat_map(|v| v.to_bits().to_le_bytes()) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        h
    }
}
