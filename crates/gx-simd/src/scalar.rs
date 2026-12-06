//! The scalar kernels: the specification every other level equals bit for
//! bit. Callers have checked every shape and bound (`kernels`), so no sum
//! here leaves `i32`.

use crate::{Block, Dims, TILE};

/// `gemm` over the packed layout, a tile of 16 outputs at a time.
pub(crate) fn gemm(x: &[u8], w: &[Block], bias: &[i32], d: Dims, out: &mut [i32]) {
    let groups = d.k / 4;
    if d.n == 0 {
        return;
    }
    for (xr, or) in x
        .chunks_exact(d.k.max(1))
        .zip(out.chunks_exact_mut(d.n))
        .take(d.m)
    {
        for (t, (ot, bt)) in or.chunks_mut(TILE).zip(bias.chunks(TILE)).enumerate() {
            let mut acc = [0i32; TILE];
            acc[..bt.len()].copy_from_slice(bt);
            let tile = &w[t * groups..(t + 1) * groups];
            for (blk, a) in tile.iter().zip(xr.as_chunks::<4>().0) {
                for (s, wc) in acc.iter_mut().zip(blk.0.as_chunks::<4>().0) {
                    *s += dot4(a, wc);
                }
            }
            ot.copy_from_slice(&acc[..ot.len()]);
        }
    }
    if d.k == 0 {
        for or in out.chunks_exact_mut(d.n) {
            or.copy_from_slice(bias);
        }
    }
}

fn dot4(a: &[u8], w: &[i8]) -> i32 {
    a.iter()
        .zip(w)
        .map(|(a, w)| i32::from(*a) * i32::from(*w))
        .sum()
}

pub(crate) fn dot(a: &[u8], w: &[i8]) -> i32 {
    dot4(a, w)
}
