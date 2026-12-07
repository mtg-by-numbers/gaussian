//! The parameter store: `mlp/1`'s six dense layers in one flat `f32` vector,
//! the same layout for weights, gradients and an optimiser's moments.
//!
//! Design: the nets plan's trainer section; module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Layer `l` ([`Layer`], in [`LAYERS`] order) holds `n * k` weights, output
//! by input (row `j` is output `j`'s weights, the layout of
//! `gx_simd::f32::gemm`), then `n` biases. One vector makes an optimiser's
//! step, a shard's reduction and the digest one pass each.

use crate::quant::POLICY_MAX;
use gx_infer::mlp::model::{HID, OPT_IN, TRUNK_IN};
use gx_infer::mlp::{EMB, OBJ, SEAT_IN};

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

/// Each layer's (`k` inputs, `n` outputs), in [`Layer`] order.
pub const LAYERS: [(usize, usize); 6] = [
    (OBJ, EMB),
    (SEAT_IN, HID),
    (TRUNK_IN, HID),
    (HID, 1),
    (OPT_IN, HID),
    (HID, 1),
];

/// Where layer `i` starts in the vector.
const fn start(i: usize) -> usize {
    let (mut at, mut j) = (0, 0);
    while j < i {
        at += LAYERS[j].1 * (LAYERS[j].0 + 1);
        j += 1;
    }
    at
}

/// The policy layer's widest initial weight: three quarters of
/// [`POLICY_MAX`], where Glorot's 0.30 for its 64 inputs would clip four
/// in ten weights at the start.
pub const POLICY_INIT: f64 = 0.75 * POLICY_MAX;

/// Parameters in all.
pub const LEN: usize = start(LAYERS.len());

/// One value per parameter: weights, a gradient or a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    /// Every layer's weights then biases, in [`Layer`] order.
    pub data: Vec<f32>,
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
    /// Every value zero.
    pub fn zeros() -> Params {
        Params {
            data: vec![0.0; LEN],
        }
    }

    /// Seeded weights: layer by layer, each weight uniform in `[-a, a)`, `a =
    /// sqrt(6 / (k + n))` (Glorot; for the policy layer at most
    /// [`POLICY_INIT`], so no initial weight clips at its fixed scale), then
    /// each bias uniform in `[0, 0.1)` so a clamped unit starts open; one
    /// splitmix64 stream from `seed`.
    pub fn init(seed: u64) -> Params {
        let mut x = seed;
        let mut p = Params::zeros();
        for (i, &(k, n)) in LAYERS.iter().enumerate() {
            let mut a = (6.0 / (k + n) as f64).sqrt();
            if i == Layer::Policy as usize {
                a = a.min(POLICY_INIT);
            }
            let a = a as f32;
            let (w, b) = p.data[start(i)..start(i + 1)].split_at_mut(n * k);
            w.iter_mut()
                .for_each(|v| *v = (unit(&mut x) * 2.0 - 1.0) * a);
            b.iter_mut().for_each(|v| *v = unit(&mut x) * 0.1);
        }
        p
    }

    /// Layer `l`'s weights and biases.
    pub fn layer(&self, l: Layer) -> (&[f32], &[f32]) {
        let (i, (k, n)) = (l as usize, LAYERS[l as usize]);
        self.data[start(i)..start(i + 1)].split_at(n * k)
    }

    /// Layer `l`'s weights and biases, to change.
    pub fn layer_mut(&mut self, l: Layer) -> (&mut [f32], &mut [f32]) {
        let (i, (k, n)) = (l as usize, LAYERS[l as usize]);
        self.data[start(i)..start(i + 1)].split_at_mut(n * k)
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
