//! Scalar specifications for the QAT element-wise `f32` kernels.
//!
//! Inlined into every level's code via [`super::spec`] so every tier matches
//! these bits identically.

use super::RequantOut;

#[inline(always)]
pub(crate) fn expand_u7(src: &[u8], out: &mut [f32]) {
    for (o, &b) in out.iter_mut().zip(src) {
        *o = f32::from(b & 0x7f) / 127.0;
    }
}

#[inline(always)]
pub(crate) fn requant_act(acc: &[i32], mult: i32, shift: u8, mut out: RequantOut<'_>) {
    let half = 1i64 << (shift - 1);
    let check_top = shift <= 56;
    let top = if check_top { 127i64 << shift } else { i64::MAX };
    for i in 0..acc.len() {
        let p = i64::from(acc[i]) * i64::from(mult);
        let u = ((p + half) >> shift).clamp(0, 127) as u8;
        out.out_u8[i] = u;
        let uf = f32::from(u);
        out.y[i] = uf / 127.0;
        out.mask[i] = p > 0 && (!check_top || p < top);
        if let Some(ref mut iv) = out.ints {
            iv[i] = uf;
        }
    }
}

#[inline(always)]
pub(crate) fn quantize_i8_deq(src: &[f32], scale: f64, q_out: &mut [i8], deq_out: &mut [f32]) {
    for ((q, d), &v) in q_out.iter_mut().zip(deq_out.iter_mut()).zip(src) {
        let x = f64::from(v) / scale;
        let ax = x.abs();
        let qi = if ax >= 126.5 {
            if x.is_sign_negative() { -127 } else { 127 }
        } else {
            let n = ax as u32;
            let r = (n + u32::from(ax - f64::from(n) >= 0.5)) as i8;
            if x.is_sign_negative() { -r } else { r }
        };
        *q = qi;
        *d = (f64::from(qi) * scale) as f32;
    }
}
