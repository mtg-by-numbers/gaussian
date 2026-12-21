//! Bit-exactness and shape-checking tests for `requant_i8`, `attn_qk_scores`,
//! and `attn_wv_u8` across every SIMD level the host supports.

gx_alloc::install!();

use gx_simd::{AttnShape, Level, ShapeError, Tier, attn_qk_scores, attn_wv_u8, requant_i8};

fn lcg(s: &mut u64) -> u64 {
    *s = s
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    *s >> 32
}

fn host_levels() -> Vec<Level> {
    let top = Level::detect();
    let mut out = vec![Level::SCALAR];
    for t in [Tier::Avx2, Tier::Avx512Vnni] {
        let lv = top.cap(t);
        if !out.contains(&lv) {
            out.push(lv);
        }
    }
    out
}

#[test]
fn requant_i8_matches_scalar_all_levels() {
    let mut s = 0x51a7_cafe_1234_5678u64;
    let acc: Vec<i32> = (0..257)
        .map(|_| ((lcg(&mut s) % 200_000) as i32) - 100_000)
        .collect();
    for (mult, shift) in [(1, 1), (3, 7), (17, 10), (1023, 15)] {
        let mut ref_out = vec![0i8; acc.len()];
        requant_i8(Level::SCALAR, &acc, mult, shift, &mut ref_out).expect("scalar");
        for lv in host_levels() {
            let mut got = vec![0i8; acc.len()];
            requant_i8(lv, &acc, mult, shift, &mut got).expect("level");
            assert_eq!(got, ref_out, "requant_i8 mismatch at {}", lv.name());
        }
    }
    assert_eq!(
        requant_i8(Level::SCALAR, &acc, 1, 0, &mut vec![0; acc.len()]),
        Err(ShapeError::Shift(0))
    );
}

#[test]
fn attn_qk_scores_matches_scalar_all_levels() {
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    for (m, d, n_heads) in [
        (0, 96, 3),
        (1, 96, 3),
        (2, 96, 3),
        (7, 96, 3),
        (20, 96, 3),
        (33, 96, 3),
        (11, 64, 4),
        (9, 48, 3),
        (5, 72, 2),
    ] {
        let d_head = d / n_heads;
        let q: Vec<u8> = (0..m * d).map(|_| (lcg(&mut s) % 128) as u8).collect();
        let k: Vec<i8> = (0..m * d)
            .map(|_| ((lcg(&mut s) % 255) as i32 - 127) as i8)
            .collect();
        for h in 0..n_heads {
            let shape = AttnShape {
                m,
                d,
                d_head,
                head_off: h * d_head,
            };
            let mut ref_out = vec![0i32; m * m];
            attn_qk_scores(Level::SCALAR, &q, &k, shape, &mut ref_out).expect("scalar");
            for lv in host_levels() {
                let mut got = vec![0i32; m * m];
                attn_qk_scores(lv, &q, &k, shape, &mut got).expect("level");
                assert_eq!(
                    got,
                    ref_out,
                    "attn_qk_scores mismatch at {} (m={m}, d={d}, d_head={d_head}, h={h})",
                    lv.name()
                );
            }
        }
    }
    // Rejects activation > 127.
    let bad_q = [128u8; 32];
    let k = [1i8; 32];
    let mut out = [0i32; 1];
    assert_eq!(
        attn_qk_scores(
            Level::detect(),
            &bad_q,
            &k,
            AttnShape {
                m: 1,
                d: 32,
                d_head: 32,
                head_off: 0,
            },
            &mut out
        ),
        Err(ShapeError::Activation {
            index: 0,
            value: 128
        })
    );
}

#[test]
fn attn_wv_u8_matches_scalar_all_levels() {
    let mut s = 0xdead_beef_feed_faceu64;
    for (m, d, n_heads) in [
        (0, 96, 3),
        (1, 96, 3),
        (7, 96, 3),
        (25, 96, 3),
        (13, 64, 4),
        (9, 52, 4),
        (6, 72, 2),
    ] {
        let d_head = d / n_heads;
        let v: Vec<u8> = (0..m * d).map(|_| (lcg(&mut s) % 128) as u8).collect();
        let mut raw: Vec<i32> = (0..m)
            .map(|i| {
                if i % 3 == 0 {
                    0
                } else {
                    (lcg(&mut s) % 1000) as i32
                }
            })
            .collect();
        let sum: i64 = raw.iter().map(|&x| i64::from(x)).sum();
        if sum > 0 {
            let mut rem = 65_536i32;
            for x in raw.iter_mut() {
                let w = ((i64::from(*x) * 65_536) / sum) as i32;
                *x = w;
                rem -= w;
            }
            if let Some(first) = raw.first_mut() {
                *first += rem;
            }
        }
        for h in 0..n_heads {
            let shape = AttnShape {
                m,
                d,
                d_head,
                head_off: h * d_head,
            };
            let mut ref_out = vec![0u8; d_head];
            attn_wv_u8(Level::SCALAR, &raw, &v, shape, &mut ref_out).expect("scalar");
            for lv in host_levels() {
                let mut got = vec![0u8; d_head];
                attn_wv_u8(lv, &raw, &v, shape, &mut got).expect("level");
                assert_eq!(
                    got,
                    ref_out,
                    "attn_wv_u8 mismatch at {} (m={m}, d={d}, d_head={d_head}, h={h})",
                    lv.name()
                );
            }
        }
    }
}
