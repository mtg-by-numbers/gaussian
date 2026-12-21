//! `gx-simd`: the exact integer kernels a net runs, a scalar reference for
//! each, and the dispatch [`Level`] that picks an instruction set once per
//! process.
//!
//! Design: [the net contract](../../../docs/search-bot.md#nets-the-model-contract); crate
//! graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! **The numbers.** Activations are `u8` in `0..=127`, weights `i8`, sums
//! `i32`. A product is at most `127 * 128 = 16,256` in size, so a dot of
//! length `k` with a bias `b` stays inside `i32` whenever
//! `|b| <= i32::MAX - 16,256 * k`; every kernel refuses a call that breaks
//! that bound (a [`ShapeError`]) before it computes anything. Integer addition
//! without overflow is associative, so any lane split, tile order or reduction
//! tree gives the one mathematical sum: **every level returns the scalar
//! level's bits**, and the tests hold every level the host has to it. Rounding
//! happens only in [`requant`] and [`narrow`], element-wise, in `i64`, the same
//! source on every level (vectorised at the tiers that have one).
//!
//! **Levels.** A [`Level`] is built only by [`Level::detect`] (what the CPU
//! and the operating system support), [`Level::cap`] and [`Level::from_env`]
//! (`GX_SIMD=scalar|avx2|avx512`), which can only lower it; holding one is the
//! proof that its instructions run here. The caller detects once and passes
//! the value to every call; no kernel detects.
//!
//! **Each row alone.** `gemm` computes every batch row by itself, so row `i`
//! of a batch equals the same row computed alone, at any batch size.
//!
//! **Floats, for the trainer only.** [`f32`](mod@f32) holds the trainer's `f32`
//! kernels: one canonical order for every sum (16 lanes, unfused), its own
//! `exp` and `ln`, the same bits at every level and on every machine.

#![deny(unsafe_code)]

mod elem;
pub mod f32;
mod gemm;
mod level;
mod scalar;
// x86 holds every unsafe block of the crate, each with its SAFETY note:
// calls into #[target_feature] kernels under a detected Level, and raw loads.
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
mod x86;

pub use elem::{
    AttnShape, add_row, argmax, attn_qk_scores, attn_wv_u8, layernorm_u7, narrow, pool_max,
    pool_sum, requant, requant_i8,
};
pub use gemm::{dot, gemm, pack, packed_len};
pub use level::{EnvError, Level, Tier};

/// The largest activation: the front end clamps to `0..=127`, so a pair of
/// products never saturates the 16-bit step of the AVX2 dot.
pub const MAX_ACT: u8 = 127;

/// The largest size of one product: `127 * 128`.
pub const MAX_PRODUCT: i64 = 127 * 128;

/// Columns of one weight tile: one 512-bit register of `i32` sums.
pub const TILE: usize = 16;

/// Sixty-four packed weights: 16 output columns by 4 consecutive inputs
/// (`[column][input]`), aligned to a cache line so a load never splits one.
#[repr(C, align(64))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Block(pub [i8; 64]);

impl Block {
    /// All weights zero.
    pub const ZERO: Block = Block([0; 64]);
}

/// A `gemm`'s shape: `m` batch rows of `k` inputs to `n` outputs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Dims {
    /// Batch rows.
    pub m: usize,
    /// Inputs per row, a multiple of 4 (pad with zero inputs).
    pub k: usize,
    /// Outputs per row.
    pub n: usize,
}

/// A call a kernel refuses, before it computes anything.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShapeError {
    /// A slice is not the length the shape gives.
    Len {
        /// Which argument.
        what: &'static str,
        /// The length the shape needs.
        want: usize,
        /// The length passed.
        got: usize,
    },
    /// `k` is not a multiple of 4.
    K(usize),
    /// A sum could leave `i32`: `16,256 * k + |bias|` passes `i32::MAX`.
    Overflow {
        /// Products per sum.
        k: usize,
        /// The largest bias in size (0 for a dot).
        bias: i64,
    },
    /// An activation above [`MAX_ACT`].
    Activation {
        /// Its index in the activation slice.
        index: usize,
        /// Its value.
        value: u8,
    },
    /// A pool row names a group past the output.
    Group {
        /// The row.
        row: usize,
        /// The group it names.
        group: u8,
    },
    /// A shift outside the kernel's range.
    Shift(u8),
    /// `argmax` of nothing, or of more than 65,535 values.
    Count(usize),
    /// `f32::clamp` bounds that are NaN or out of order.
    Bounds,
    /// A value that is NaN or infinite ([`f32::finite`]).
    NonFinite {
        /// Its index.
        index: usize,
    },
}

impl core::fmt::Display for ShapeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            ShapeError::Len { what, want, got } => write!(f, "{what}: length {got}, want {want}"),
            ShapeError::K(k) => write!(f, "k = {k} is not a multiple of 4"),
            ShapeError::Overflow { k, bias } => {
                write!(f, "a sum of {k} products and bias {bias} can leave i32")
            }
            ShapeError::Activation { index, value } => {
                write!(f, "activation {index} is {value}, above {MAX_ACT}")
            }
            ShapeError::Group { row, group } => {
                write!(f, "row {row} names group {group}, past the output")
            }
            ShapeError::Shift(s) => write!(f, "shift {s} out of range"),
            ShapeError::Count(n) => write!(f, "argmax over {n} values (1 to 65,535)"),
            ShapeError::Bounds => write!(f, "clamp bounds are NaN or out of order"),
            ShapeError::NonFinite { index } => write!(f, "value {index} is NaN or infinite"),
        }
    }
}

impl std::error::Error for ShapeError {}
