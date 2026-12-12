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
    t.iter().zip(z).map(|(&t, z)| f64::from(t) * (s.ln() - (z - max))).sum()
}

fn xent_masked(z: &[f64], t: &[f32], mask: &[bool]) -> f64 {
    if mask.is_empty() {
        return xent(z, t);
    }
    let max = z.iter().zip(mask).filter_map(|(&v, &m)| m.then_some(v)).fold(f64::NEG_INFINITY, f64::max);
    if !max.is_finite() {
        return 0.0;
    }
    let s: f64 = z.iter().zip(mask).filter(|&(_, &m)| m).map(|(&v, _)| (v - max).exp()).sum();
    t.iter().zip(z).zip(mask).filter(|&(_, &m)| m).map(|((&t, z), _)| f64::from(t) * (s.ln() - (z - max))).sum()
}

/// The loss of `x` against `t` under `p`, in `f64`.
fn loss64(c: &Config, p: &[f64], x: &Input, t: &Target<'_>) -> f64 {
    let f = |v: &[u8]| {
        v.iter()
            .map(|&b| f64::from(gx_train::input::UNIT_LUT[usize::from(b & 0x7f)]))
            .collect::<Vec<f64>>()
    };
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
        for (i, &r) in x.refs[j].iter().enumerate() {
            if r != gx_train::input::NO_OBJ {
                let r = usize::from(r);
                row[OPTION.len() + i * EMB..][..EMB].copy_from_slice(&emb[r * EMB..][..EMB]);
            }
        }
        for (i, &r) in x.opt_seats[j].iter().enumerate() {
            if r != gx_train::input::NO_SEAT {
                let r = usize::from(r);
                row[OPTION.len() + 3 * EMB + i * HID..][..HID]
                    .copy_from_slice(&tr[r * HID..][..HID]);
            }
        }
    }
    let oh = cut(dense(p, 4, &opt_in, n));
    loss += f64::from(c.policy) * xent_masked(&dense(p, 5, &oh, n), t.policy, t.policy_mask);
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
            policy_mask: &[],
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
fn the_whole_net_matches_finite_differences() {
    let c = Config {
        policy: 0.5,
        ..Config::default()
    };
    let mut r = Rng(11);
    for (seed, k) in [(1, 0), (2, 1)] {
        let o = obs(seed, k);
        let x = Input::new(&o.obs(), 4).expect("an input");
        assert!(
            x.seats >= 2 && x.opts >= 2 && x.objs >= 8,
            "a sample that exercises every head"
        );
        assert!(
            x.opt_seats.iter().any(|s| s[0] != gx_train::input::NO_SEAT)
                && x.refs.iter().any(|r| r[0] != gx_train::input::NO_OBJ)
        );
        let (tv, tp) = (shares(&mut r, x.seats), shares(&mut r, x.opts));
        let t = Target {
            value: &tv,
            policy: &tp,
            policy_mask: &[],
        };
        let p = Params::init(seed);
        let mut g = Params::zeros();
        let loss = net::loss_grad(Level::SCALAR, &c, &p, &x, &t, &mut Work::default(), &mut g)
            .expect("a gradient");
        let p64: Vec<f64> = p.data.iter().map(|&v| f64::from(v)).collect();
        let l64 = loss64(&c, &p64, &x, &t);
        assert!(
            (f64::from(loss.total()) - l64).abs() <= 1e-5 * (1.0 + l64),
            "loss {} against {l64}",
            loss.total()
        );
        let fd = |d: &[f64]| {
            let h = 1e-6;
            let at = |s: f64| {
                loss64(
                    &c,
                    &p64.iter()
                        .zip(d)
                        .map(|(p, d)| p + s * d)
                        .collect::<Vec<_>>(),
                    &x,
                    &t,
                )
            };
            (at(h) - at(-h)) / (2.0 * h)
        };
        let mut at = 0;
        for (i, &(k, n)) in LAYERS.iter().enumerate() {
            let (ws, len) = (n * k, n * (k + 1));
            let picks = (0..12)
                .map(|_| at + (r.next() as usize) % ws)
                .chain((0..n.min(4)).map(|j| at + ws + j));
            for idx in picks {
                let mut d = vec![0.0; p64.len()];
                d[idx] = 1.0;
                let (got, want) = (f64::from(g.data[idx]), fd(&d));
                assert!(
                    (got - want).abs() <= 2e-5 + 1e-3 * want.abs(),
                    "layer {i} parameter {idx}: {got} against {want}"
                );
            }
            at += len;
        }
        let d: Vec<f64> = (0..p64.len()).map(|_| r.f() * 2.0 - 1.0).collect();
        let got: f64 = g.data.iter().zip(&d).map(|(g, d)| f64::from(*g) * d).sum();
        let want = fd(&d);
        assert!(
            (got - want).abs() <= 1e-3 * (1.0 + want.abs()),
            "direction: {got} against {want}"
        );
        for lv in Level::detect().available() {
            let mut g2 = Params::zeros();
            let l2 = net::loss_grad(lv, &c, &p, &x, &t, &mut Work::default(), &mut g2)
                .expect("a gradient");
            assert_eq!(
                (l2.total().to_bits(), g2.digest()),
                (loss.total().to_bits(), g.digest()),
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
        policy_mask: &[],
    };
    let r = net::forward(Level::SCALAR, &c, &p, &x, &t, &mut w);
    assert!(matches!(r, Err(Error::Input(_))), "{r:?}");
    let mut nan = vec![0.25; x.seats];
    nan[1] = f32::NAN;
    let t = Target {
        value: &nan,
        policy: &[],
        policy_mask: &[],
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
    let bad_mask = Target { value: &[], policy: &[], policy_mask: &[true; 3] };
    assert!(matches!(net::forward(Level::SCALAR, &c, &p, &x, &bad_mask, &mut w), Err(Error::Input(_))));
}

#[test]
fn masked_policy_matches_finite_differences_and_excludes_non_candidates() {
    let c = Config { value: 0.5, policy: 1.0, ..Config::default() };
    let (mut r, o, p) = (Rng(29), obs(1, 0), Params::init(4));
    let x = Input::new(&o.obs(), 4).expect("input");
    let (tv, tp_all) = (shares(&mut r, x.seats), shares(&mut r, x.opts));
    let eval = |lv: Level, x: &Input, t: &Target<'_>| {
        let mut g = Params::zeros();
        (net::loss_grad(lv, &c, &p, x, t, &mut Work::default(), &mut g).expect("grad"), g)
    };
    // Every row marked gives the unmarked loss and gradient bit for bit.
    let all_true = vec![true; x.opts];
    let (lu, gu) = eval(Level::SCALAR, &x, &Target { value: &tv, policy: &tp_all, policy_mask: &[] });
    let (la, ga) = eval(Level::SCALAR, &x, &Target { value: &tv, policy: &tp_all, policy_mask: &all_true });
    assert_eq!((la.value.to_bits(), la.policy.to_bits(), ga.digest()), (lu.value.to_bits(), lu.policy.to_bits(), gu.digest()));
    // Masked policy gradient check against f64 finite differences.
    let mask = [true, false, true, true, false, false, true, false];
    let raw: Vec<f64> = mask.iter().map(|&m| if m { r.f() + 0.05 } else { 0.0 }).collect();
    let sum: f64 = raw.iter().sum();
    let tp: Vec<f32> = raw.iter().map(|&v| (v / sum) as f32).collect();
    let t = Target { value: &tv, policy: &tp, policy_mask: &mask };
    let (loss, g) = eval(Level::SCALAR, &x, &t);
    let p64: Vec<f64> = p.data.iter().map(|&v| f64::from(v)).collect();
    let l64 = loss64(&c, &p64, &x, &t);
    assert!((f64::from(loss.total()) - l64).abs() <= 1e-5 * (1.0 + l64));
    let fd = |d: &[f64]| {
        let at = |s: f64| loss64(&c, &p64.iter().zip(d).map(|(p, d)| p + s * d).collect::<Vec<_>>(), &x, &t);
        (at(1e-6) - at(-1e-6)) / 2e-6
    };
    let mut at = 0;
    for (i, &(k, n)) in LAYERS.iter().enumerate() {
        let ws = n * k;
        for idx in (0..4).map(|_| at + (r.next() as usize) % ws).chain((0..n.min(2)).map(|j| at + ws + j)) {
            let mut d = vec![0.0; p64.len()];
            d[idx] = 1.0;
            let (got, want) = (f64::from(g.data[idx]), fd(&d));
            assert!((got - want).abs() <= 2e-5 + 1e-3 * want.abs(), "layer {i} {idx}: {got} vs {want}");
        }
        at += n * (k + 1);
    }
    let dir: Vec<f64> = (0..p64.len()).map(|_| r.f() * 2.0 - 1.0).collect();
    let got: f64 = g.data.iter().zip(&dir).map(|(g, d)| f64::from(*g) * d).sum();
    let want = fd(&dir);
    assert!((got - want).abs() <= 1e-3 * (1.0 + want.abs()), "dir: {got} vs {want}");
    for lv in Level::detect().available() {
        let (l2, g2) = eval(lv, &x, &t);
        assert_eq!((l2.total().to_bits(), g2.digest()), (loss.total().to_bits(), g.digest()));
    }
    // Perturbing masked-out option rows changes neither loss nor gradient.
    let (mut o_mut, w) = (o.clone(), usize::from(OPTION2_W));
    for (j, _) in mask.iter().enumerate().filter(|&(_, &m)| !m) {
        o_mut.options[j * w..(j + 1) * w].iter_mut().for_each(|v| *v = if *v == 0 { 9 } else { 0 });
    }
    let (lm, gm) = eval(Level::SCALAR, &Input::new(&o_mut.obs(), 4).expect("mut"), &t);
    assert_eq!((lm.value.to_bits(), lm.policy.to_bits(), gm.digest()), (loss.value.to_bits(), loss.policy.to_bits(), g.digest()));
    // A zero-option observation adds no policy loss or policy gradient.
    let mut o_zero = o;
    (o_zero.n, o_zero.options) = (0, Vec::new());
    let tz = Target { value: &tv, policy: &[], policy_mask: &[] };
    let (lz, gz) = eval(Level::SCALAR, &Input::new(&o_zero.obs(), 4).expect("zero"), &tz);
    assert_eq!(lz.policy, 0.0);
    let (pw, pb) = gz.layer(gx_train::param::Layer::Policy);
    let (ow, ob) = gz.layer(gx_train::param::Layer::Option);
    assert!(pw.iter().chain(pb).chain(ow).chain(ob).all(|&v| v == 0.0));
}
