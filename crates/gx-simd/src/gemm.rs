//! The matrix kernels: `pack`, `gemm` and `dot`, a kernel per tier, each
//! call checked into a [`ShapeError`] before it computes anything, and the
//! checks the element-wise kernels share.

use crate::{Block, Dims, Level, MAX_ACT, MAX_PRODUCT, ShapeError, TILE};

#[cfg(not(target_arch = "x86_64"))]
use crate::scalar::portable as arch;
#[cfg(target_arch = "x86_64")]
use crate::x86 as arch;

/// The number of [`Block`]s `pack` writes for `n` outputs of `k` inputs:
/// `ceil(n / 16)` tiles of `k / 4` blocks.
pub fn packed_len(n: usize, k: usize) -> usize {
    n.div_ceil(TILE) * (k / 4)
}

fn pack_full_tile(w: &[i8], row_base: usize, k: usize, tile_blks: &mut [Block]) {
    for (g, blk) in tile_blks.iter_mut().enumerate() {
        let g4 = 4 * g;
        for (c, four) in blk.0.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let off = (row_base + c) * k + g4;
            four.copy_from_slice(&w[off..off + 4]);
        }
    }
}

fn pack_tail_tile(w: &[i8], row_base: usize, n: usize, k: usize, tile_blks: &mut [Block]) {
    for (g, blk) in tile_blks.iter_mut().enumerate() {
        let g4 = 4 * g;
        for (c, four) in blk.0.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let col = row_base + c;
            if col < n {
                let off = col * k + g4;
                four.copy_from_slice(&w[off..off + 4]);
            } else {
                four.fill(0);
            }
        }
    }
}

/// Lays out `w` (`n` rows of `k` weights, row-major: output by input) for
/// `gemm`: tile `t` holds outputs `16t..16t+16`, its block `g` holds inputs
/// `4g..4g+4` of each of them (`[n/16][k/4][16][4]`), the last tile's missing
/// outputs zero. Done once when a net loads.
pub fn pack(w: &[i8], n: usize, k: usize, out: &mut [Block]) -> Result<(), ShapeError> {
    if !k.is_multiple_of(4) {
        return Err(ShapeError::K(k));
    }
    len("w", n.checked_mul(k), w.len())?;
    len("packed", Some(packed_len(n, k)), out.len())?;
    let groups = k / 4;
    if groups == 0 {
        return Ok(());
    }
    let full_tiles = n / TILE;
    for (tile, tile_blks) in out.chunks_exact_mut(groups).enumerate() {
        let row_base = tile * TILE;
        if tile < full_tiles {
            pack_full_tile(w, row_base, k, tile_blks);
        } else {
            pack_tail_tile(w, row_base, n, k, tile_blks);
        }
    }
    Ok(())
}

/// `out[r][j] = bias[j] + sum over i of x[r][i] * w[j][i]` for `d.m` rows,
/// `w` packed by [`pack`] for `d.n` outputs of `d.k` inputs. `x` is `m` rows
/// of `k` activations, each at most [`MAX_ACT`]; `out` is `m` rows of `n`.
/// Every row is computed alone.
pub fn gemm(
    level: Level,
    x: &[u8],
    w: &[Block],
    bias: &[i32],
    d: Dims,
    out: &mut [i32],
) -> Result<(), ShapeError> {
    if !d.k.is_multiple_of(4) {
        return Err(ShapeError::K(d.k));
    }
    len("x", d.m.checked_mul(d.k), x.len())?;
    len("w", Some(packed_len(d.n, d.k)), w.len())?;
    len("bias", Some(d.n), bias.len())?;
    len("out", d.m.checked_mul(d.n), out.len())?;
    biases(d.k, bias)?;
    acts(level, x)?;
    arch::gemm(level, x, w, bias, d, out);
    Ok(())
}

/// `sum over i of a[i] * w[i]`: activations at most [`MAX_ACT`], equal lengths.
pub fn dot(level: Level, a: &[u8], w: &[i8]) -> Result<i32, ShapeError> {
    len("w", Some(a.len()), w.len())?;
    bound(a.len(), 0)?;
    acts(level, a)?;
    Ok(arch::dot(level, a, w))
}

/// `got` must equal `want` (`None`: the shape's product left `usize`).
pub(crate) fn len(what: &'static str, want: Option<usize>, got: usize) -> Result<(), ShapeError> {
    match want {
        Some(w) if w == got => Ok(()),
        w => Err(ShapeError::Len {
            what,
            want: w.unwrap_or(usize::MAX),
            got,
        }),
    }
}

/// A sum of `k` products plus a bias of size `bias` must stay in `i32`.
pub(crate) fn bound(k: usize, bias: i64) -> Result<(), ShapeError> {
    let most = (k as u128) * (MAX_PRODUCT as u128) + bias as u128;
    if most > i32::MAX as u128 {
        return Err(ShapeError::Overflow { k, bias });
    }
    Ok(())
}

/// Every bias inside the bound at `k`: two `i32` compares a bias against the
/// limit, then the largest in size only when one is outside.
fn biases(k: usize, bias: &[i32]) -> Result<(), ShapeError> {
    bound(k, 0)?;
    let lim = (i64::from(i32::MAX) - MAX_PRODUCT * k as i64) as i32;
    if !bias
        .iter()
        .fold(false, |bad, b| bad | (*b > lim) | (*b < -lim))
    {
        return Ok(());
    }
    let big = bias.iter().map(|b| i64::from(*b).abs()).max().unwrap_or(0);
    bound(k, big)
}

/// Every activation at most [`MAX_ACT`]: one pass of `or`, then the first
/// offender only when there is one.
pub(crate) fn acts(level: Level, x: &[u8]) -> Result<(), ShapeError> {
    if arch::or_bytes(level, x) <= MAX_ACT {
        return Ok(());
    }
    match x.iter().position(|v| *v > MAX_ACT) {
        Some(index) => Err(ShapeError::Activation {
            index,
            value: x[index],
        }),
        None => Ok(()),
    }
}
