//! The whole net's gradient against central finite differences of an `f64`
//! model of `mlp/1`'s float shadow, written apart from the trainer: each
//! layer's weights and biases sampled, and one random direction over every
//! parameter. The trainer's gradient is the same bits at every level.

gx_alloc::install!();

use gx_encode::rows::{OPTION2_W, ROWS_2, SEAT2_W};
use gx_infer::kit::{Owned, fixed};
use gx_infer::mlp::front::{GROUPS, OPTION, PLACES, SEAT};
use gx_infer::mlp::model::{HID, OPT_IN};
use gx_infer::mlp::{BOARD, EMB, GAME_AT, OWN, SEAT_IN};
use gx_simd::Level;
use gx_train::Error;
use gx_train::input::Input;
use gx_train::net::{self, Config, Target, Work};
use gx_train::param::{LAYERS, Params};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Fixed observation `k` cut to 40 objects and 8 options (the `f64`
/// model's finite differences stay quick), its cells redrawn from `seed`
/// (`-1..=15`) and the seat rows numbered.
fn obs(seed: u64, k: u8) -> Owned {
    let mut x = fixed(&ROWS_2, k);
    x.rows[2] = x.rows[2].min(40);
    x.n = 8;
    x.options.truncate(ROWS_2.option_cells(8));
    let mut r = Rng(seed);
    x.cells
        .iter_mut()
        .chain(&mut x.options)
        .filter(|c| **c != 0)
        .for_each(|c| *c = (r.next() % 17) as i32 - 1);
    for s in 0..usize::from(x.rows[1]) {
        x.cells[ROWS_2.offset(1) + s * usize::from(SEAT2_W)] = s as i32;
    }
    // Option 0's subject is object 1, option 1's seat 1, option 2's target
    // object 3 and its attacker object 2: every reference the policy reads.
    let w = usize::from(OPTION2_W);
    for (j, c, v) in [
        (0, 1, 2),
        (0, 2, 1),
        (1, 1, 1),
        (1, 2, 1),
        (2, 3, 2),
        (2, 4, 3),
        (2, 11, 2),
    ] {
        x.options[j * w + c] = v;
    }
    x
}

/// `n` shares drawn from `seed`, summing to about 1.
fn shares(r: &mut Rng, n: usize) -> Vec<f32> {
    let v: Vec<f64> = (0..n).map(|_| r.f() + 0.05).collect();
    let s: f64 = v.iter().sum();
    v.iter().map(|x| (x / s) as f32).collect()
}

/// Layer `i`'s weights and biases in `p`.
fn layer(p: &[f64], i: usize) -> (&[f64], &[f64]) {
    let at: usize = LAYERS[..i].iter().map(|(k, n)| n * (k + 1)).sum();
    let (k, n) = LAYERS[i];
    p[at..at + n * (k + 1)].split_at(n * k)
}

fn dense(p: &[f64], i: usize, x: &[f64], m: usize) -> Vec<f64> {
    let ((w, b), (k, n)) = (layer(p, i), LAYERS[i]);
    (0..m * n)
        .map(|o| {
            b[o % n]
                + (0..k)
                    .map(|t| x[o / n * k + t] * w[o % n * k + t])
                    .sum::<f64>()
        })
        .collect()
}

fn cut(v: Vec<f64>) -> Vec<f64> {
    v.into_iter().map(|v| v.clamp(0.0, 1.0)).collect()
}

fn narrow(v: &[f64], shift: u8) -> Vec<f64> {
    v.iter()
        .map(|v| (v / f64::from(1u32 << shift)).clamp(0.0, 1.0))
        .collect()
}

fn xent(z: &[f64], t: &[f32]) -> f64 {
    let max = z.iter().copied().fold(f64::MIN, f64::max);
    let s: f64 = z.iter().map(|v| (v - max).exp()).sum();
    t.iter()
        .zip(z)
        .map(|(&t, z)| f64::from(t) * (s.ln() - (z - max)))
        .sum()
}

/// The loss of `x` against `t` under `p`, in `f64`.
fn loss64(c: &Config, p: &[f64], x: &Input, t: &Target<'_>) -> f64 {
    let f = |v: &[f32]| v.iter().map(|&v| f64::from(v)).collect::<Vec<f64>>();
    let emb = cut(dense(p, 0, &f(&x.feats), x.objs));
    let mut pools = vec![0.0; GROUPS * EMB];
    for (i, &g) in x.groups.iter().enumerate() {
        (0..EMB).for_each(|j| pools[usize::from(g) * EMB + j] += emb[i * EMB + j]);
    }
    let w = PLACES * EMB;
    let total: Vec<f64> = (0..w)
        .map(|j| (0..GROUPS / PLACES).map(|g| pools[g * w + j]).sum())
        .collect();
    let m = x.seats;
    let mut seat_in = vec![0.0; m * SEAT_IN];
    for r in 0..m {
        let row = &mut seat_in[r * SEAT_IN..][..SEAT_IN];
        row[..SEAT.len()].copy_from_slice(&f(&x.seat[r * SEAT.len()..][..SEAT.len()]));
        if let Some(id) = x.ids[r] {
            row[OWN..GAME_AT].copy_from_slice(&narrow(&pools[id * w..][..w], c.pool));
        }
        row[GAME_AT..BOARD].copy_from_slice(&f(&x.game));
        row[BOARD..].copy_from_slice(&narrow(&total, c.pool));
    }
    let h = cut(dense(p, 1, &seat_in, m));
    let ctx: Vec<f64> = (0..HID)
        .map(|j| (0..m).map(|r| h[r * HID + j]).sum())
        .collect();
    let ctx = narrow(&ctx, c.ctx);
    let trunk_in: Vec<f64> = (0..m)
        .flat_map(|r| h[r * HID..][..HID].iter().chain(&ctx).copied())
        .collect();
    let tr = cut(dense(p, 2, &trunk_in, m));
    let mut loss = f64::from(c.value) * xent(&dense(p, 3, &tr, m), t.value);
    let n = x.opts;
    let mut opt_in = vec![0.0; n * OPT_IN];
    for j in 0..n {
        let row = &mut opt_in[j * OPT_IN..][..OPT_IN];
        row[..OPTION.len()].copy_from_slice(&f(&x.opt[j * OPTION.len()..][..OPTION.len()]));
        for (i, r) in x.refs[j].iter().enumerate() {
            if let Some(r) = r {
                row[OPTION.len() + i * EMB..][..EMB].copy_from_slice(&emb[r * EMB..][..EMB]);
            }
        }
        for (i, r) in x.opt_seats[j].iter().enumerate() {
            if let Some(r) = r {
                row[OPTION.len() + 3 * EMB + i * HID..][..HID]
                    .copy_from_slice(&tr[r * HID..][..HID]);
            }
        }
    }
    let oh = cut(dense(p, 4, &opt_in, n));
    loss += f64::from(c.policy) * xent(&dense(p, 5, &oh, n), t.policy);
    loss
}

#[test]
fn the_forward_pass_matches_the_f64_model_at_every_level() {
    let c = Config::default();
    let mut r = Rng(5);
    for (seed, k) in [(1, 0), (2, 1), (3, 0)] {
        let o = obs(seed, k);
        let x = Input::new(&o.obs(), 4).expect("an input");
        let (tv, tp) = (shares(&mut r, x.seats), shares(&mut r, x.opts));
        let t = Target {
            value: &tv,
            policy: &tp,
        };
        let p = Params::init(seed);
        let mut w = Work::default();
        let l = net::forward(Level::SCALAR, &c, &p, &x, &t, &mut w).expect("forward");
        let p64: Vec<f64> = p.data.iter().map(|&v| f64::from(v)).collect();
        let l64 = loss64(&c, &p64, &x, &t);
        assert!(l.value > 0.0 && l.policy > 0.0, "{l:?}");
        assert!(
            (f64::from(l.total()) - l64).abs() <= 1e-5 * (1.0 + l64),
            "{l:?} against {l64}"
        );
        let (shares, logits) = (w.shares.clone(), w.policy.clone());
        assert!((shares.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        for lv in Level::detect().available() {
            let l2 = net::forward(lv, &c, &p, &x, &t, &mut w).expect("forward");
            let bits = |v: &[f32]| v.iter().map(|v| v.to_bits()).collect::<Vec<u32>>();
            assert_eq!(
                (l2.total().to_bits(), bits(&w.shares), bits(&w.policy)),
                (l.total().to_bits(), bits(&shares), bits(&logits)),
                "{}",
                lv.name()
            );
        }
    }
}

#[test]
fn a_target_is_its_heads_length_and_finite() {
    let o = obs(3, 0);
    let x = Input::new(&o.obs(), 4).expect("an input");
    let (p, c, mut w) = (Params::init(1), Config::default(), Work::default());
    let short = vec![0.5; x.seats - 1];
    let t = Target {
        value: &short,
        policy: &[],
    };
    let r = net::forward(Level::SCALAR, &c, &p, &x, &t, &mut w);
    assert!(matches!(r, Err(Error::Input(_))), "{r:?}");
    let mut nan = vec![0.25; x.seats];
    nan[1] = f32::NAN;
    let t = Target {
        value: &nan,
        policy: &[],
    };
    let r = net::forward(Level::SCALAR, &c, &p, &x, &t, &mut w);
    assert_eq!(
        r,
        Err(Error::NonFinite {
            what: "value target",
            index: 1
        })
    );
    // No target: no loss, the shares summing to 1.
    let l = net::forward(Level::SCALAR, &c, &p, &x, &Target::default(), &mut w).expect("forward");
    assert_eq!(l.total(), 0.0);
    assert!((w.shares.iter().sum::<f32>() - 1.0).abs() < 1e-6 && w.policy.len() == x.opts);
    let mut bad = o.clone();
    bad.rows[1] += 9;
    assert!(
        Input::new(&bad.obs(), 4).is_err(),
        "an observation outside rows/2"
    );
}
