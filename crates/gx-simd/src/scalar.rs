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

/// The `or` of every byte (inlined into each level's own code).
#[inline(always)]
pub(crate) fn or_bytes(x: &[u8]) -> u8 {
    x.iter().fold(0, |a, b| a | b)
}

pub(crate) fn dot(a: &[u8], w: &[i8]) -> i32 {
    dot4(a, w)
}

#[inline(always)]
pub(crate) fn requant(acc: &[i32], mult: i32, shift: u8, out: &mut [u8]) {
    let half = 1i64 << (shift - 1);
    for (o, a) in out.iter_mut().zip(acc) {
        let v = (i64::from(*a) * i64::from(mult) + half) >> shift;
        *o = v.clamp(0, 127) as u8;
    }
}

#[inline(always)]
pub(crate) fn narrow(x: &[i32], shift: u8, out: &mut [u8]) {
    for (o, v) in out.iter_mut().zip(x) {
        *o = (*v >> shift).clamp(0, 127) as u8;
    }
}

#[inline(always)]
pub(crate) fn add_row(w: &[i8], mult: i32, out: &mut [i32]) {
    for (s, v) in out.iter_mut().zip(w) {
        *s += mult * i32::from(*v);
    }
}

#[inline(always)]
pub(crate) fn pool_sum(x: &[u8], width: usize, group: &[u8], out: &mut [i32]) {
    out.fill(0);
    if width == 0 {
        return;
    }
    for (row, g) in x.chunks_exact(width).zip(group) {
        let o = &mut out[usize::from(*g) * width..][..width];
        for (s, v) in o.iter_mut().zip(row) {
            *s += i32::from(*v);
        }
    }
}

pub(crate) fn pool_max(x: &[u8], width: usize, group: &[u8], out: &mut [u8]) {
    out.fill(0);
    if width == 0 {
        return;
    }
    for (row, g) in x.chunks_exact(width).zip(group) {
        let o = &mut out[usize::from(*g) * width..][..width];
        for (s, v) in o.iter_mut().zip(row) {
            *s = (*s).max(*v);
        }
    }
}

pub(crate) fn argmax(x: &[i32]) -> u16 {
    let mut best = 0;
    for (i, v) in x.iter().enumerate() {
        if *v > x[best] {
            best = i;
        }
    }
    best as u16
}

/// The dispatch where no SIMD kernel exists: every level runs the scalar code.
#[cfg(not(target_arch = "x86_64"))]
pub(crate) mod portable {
    use crate::{Block, Dims, Level};

    pub(crate) fn gemm(_: Level, x: &[u8], w: &[Block], bias: &[i32], d: Dims, out: &mut [i32]) {
        super::gemm(x, w, bias, d, out);
    }

    pub(crate) fn or_bytes(_: Level, x: &[u8]) -> u8 {
        super::or_bytes(x)
    }

    pub(crate) fn dot(_: Level, a: &[u8], w: &[i8]) -> i32 {
        super::dot(a, w)
    }

    pub(crate) fn requant(_: Level, acc: &[i32], mult: i32, shift: u8, out: &mut [u8]) {
        super::requant(acc, mult, shift, out);
    }

    pub(crate) fn narrow(_: Level, x: &[i32], shift: u8, out: &mut [u8]) {
        super::narrow(x, shift, out);
    }

    pub(crate) fn pool_sum(_: Level, x: &[u8], width: usize, group: &[u8], out: &mut [i32]) {
        super::pool_sum(x, width, group, out);
    }

    pub(crate) fn add_row(_: Level, w: &[i8], mult: i32, out: &mut [i32]) {
        super::add_row(w, mult, out);
    }
}
