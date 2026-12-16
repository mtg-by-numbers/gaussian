//! The whole net's gradient against central finite differences of an `f64`
//! model of `mlp/1`'s float shadow, written apart from the trainer: each
//! layer's weights and biases sampled, and one random direction over every
//! parameter. The trainer's gradient is the same bits at every level. The
//! same model with other widths and card tables checks `mlp/2`'s.

gx_alloc::install!();

use gx_encode::rows::{LIBRARY_CARD, OBJECT2_W, OPTION2_W, ROWS_2, SEAT2_W};
use gx_infer::kit::{Owned, fixed};
use gx_infer::mlp::front::{GROUPS, OPTION, PLACES, SEAT};
use gx_infer::mlp::{Dims, OWN};
use gx_simd::Level;
use gx_train::Error;
use gx_train::batch::Sample;
use gx_train::cards::{self, CARDS, OPTS};
use gx_train::input::Input;
use gx_train::net::{self, Config, Loss, ShardOut, Target, Work};
use gx_train::param::{LAYERS, Params};
use gx_train::quant::Quant;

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

/// Layer `i`'s weights and biases in `p`, a net of widths `d`.
fn layer<'p>(d: &Dims, p: &'p [f64], i: usize) -> (&'p [f64], &'p [f64]) {
    let l = d.dense();
    let at: usize = l[..i].iter().map(|(k, n)| n * (k + 1)).sum();
    let (k, n) = l[i];
    p[at..at + n * (k + 1)].split_at(n * k)
}

fn dense(d: &Dims, p: &[f64], i: usize, x: &[f64], m: usize) -> Vec<f64> {
    let ((w, b), (k, n)) = (layer(d, p, i), d.dense()[i]);
    (0..m * n)
        .map(|o| {
            b[o % n]
                + (0..k)
                    .map(|t| x[o / n * k + t] * w[o % n * k + t])
                    .sum::<f64>()
        })
        .collect()
}

/// `y` with each object's or option's row of table `t` added, the tables at
/// the end of `p`.
fn tabled(d: &Dims, p: &[f64], t: usize, x: &Input, mut y: Vec<f64>) -> Vec<f64> {
    let (cards, w) = (d.cards * d.emb, d.tables()[t].1);
    let at = p.len() - cards - d.opts * d.hid + if t == OPTS { cards } else { 0 };
    for (row, y) in cards::rows(d, t, x).zip(y.chunks_exact_mut(w)) {
        if let Some(r) = row {
            (0..w).for_each(|j| y[j] += p[at + r * w + j]);
        }
    }
    y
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
    loss64_of(&Dims::V1, c, p, x, t)
}

/// [`loss64`] of a net of widths `d`.
fn loss64_of(d: &Dims, c: &Config, p: &[f64], x: &Input, t: &Target<'_>) -> f64 {
    let (emb_w, hid, seat_w, opt_w) = (d.emb, d.hid, d.seat_in(), d.opt_in());
    let f = |v: &[u8]| {
        v.iter()
            .map(|&b| f64::from(gx_train::input::UNIT_LUT[usize::from(b & 0x7f)]))
            .collect::<Vec<f64>>()
    };
    let emb = cut(tabled(d, p, CARDS, x, dense(d, p, 0, &f(&x.feats), x.objs)));
    let mut pools = vec![0.0; GROUPS * emb_w];
    for (i, &g) in x.groups.iter().enumerate() {
        (0..emb_w).for_each(|j| pools[usize::from(g) * emb_w + j] += emb[i * emb_w + j]);
    }
    let w = PLACES * emb_w;
    let total: Vec<f64> = (0..w)
        .map(|j| (0..GROUPS / PLACES).map(|g| pools[g * w + j]).sum())
        .collect();
    let m = x.seats;
    let mut seat_in = vec![0.0; m * seat_w];
    for r in 0..m {
        let row = &mut seat_in[r * seat_w..][..seat_w];
        row[..SEAT.len()].copy_from_slice(&f(&x.seat[r * SEAT.len()..][..SEAT.len()]));
        if let Some(id) = x.ids[r] {
            row[OWN..d.game_at()].copy_from_slice(&narrow(&pools[id * w..][..w], c.pool));
        }
        row[d.game_at()..d.board()].copy_from_slice(&f(&x.game));
        row[d.board()..].copy_from_slice(&narrow(&total, c.pool));
    }
    let h = cut(dense(d, p, 1, &seat_in, m));
    let ctx: Vec<f64> = (0..hid)
        .map(|j| (0..m).map(|r| h[r * hid + j]).sum())
        .collect();
    let ctx = narrow(&ctx, c.ctx);
    let trunk_in: Vec<f64> = (0..m)
        .flat_map(|r| h[r * hid..][..hid].iter().chain(&ctx).copied())
        .collect();
    let tr = cut(dense(d, p, 2, &trunk_in, m));
    let mut loss = f64::from(c.value) * xent(&dense(d, p, 3, &tr, m), t.value);
    let n = x.opts;
    let mut opt_in = vec![0.0; n * opt_w];
    for j in 0..n {
        let row = &mut opt_in[j * opt_w..][..opt_w];
        row[..OPTION.len()].copy_from_slice(&f(&x.opt[j * OPTION.len()..][..OPTION.len()]));
        for (i, &r) in x.refs[j].iter().enumerate() {
            if r != gx_train::input::NO_OBJ {
                let r = usize::from(r);
                row[OPTION.len() + i * emb_w..][..emb_w].copy_from_slice(&emb[r * emb_w..][..emb_w]);
            }
        }
        for (i, &r) in x.opt_seats[j].iter().enumerate() {
            if r != gx_train::input::NO_SEAT {
                let r = usize::from(r);
                row[OPTION.len() + 3 * emb_w + i * hid..][..hid]
                    .copy_from_slice(&tr[r * hid..][..hid]);
            }
        }
    }
    let oh = cut(tabled(d, p, OPTS, x, dense(d, p, 4, &opt_in, n)));
    loss += f64::from(c.policy) * xent_masked(&dense(d, p, 5, &oh, n), t.policy, t.policy_mask);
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

/// `mlp/2`'s gradient, card tables and all, against finite differences; the
/// table rows no card of the sample names have none.
#[test]
fn a_wide_net_with_card_tables_matches_finite_differences() {
    let d = Dims {
        emb: 12,
        hid: 20,
        cards: 64,
        opts: 32,
    };
    let (c, mut r) = (Config::default(), Rng(17));
    let mut o = obs(2, 1);
    let (ow, pw) = (usize::from(OBJECT2_W), usize::from(OPTION2_W));
    for i in 0..usize::from(o.rows[2]) {
        // Half the objects unknown, two of one card.
        o.cells[ROWS_2.offset(2) + i * ow + 2] = [0, 900 + i as i32 / 4][i % 2];
    }
    (o.options[3 * pw + 1], o.options[3 * pw + 2]) = (LIBRARY_CARD, 77);
    let x = Input::keyed(&o.obs(), 4).expect("an input");
    let (tv, tp) = (shares(&mut r, x.seats), shares(&mut r, x.opts));
    let t = Target {
        value: &tv,
        policy: &tp,
        policy_mask: &[],
    };
    let mut p = Params::init_of(d, 3);
    for t in [CARDS, OPTS] {
        assert!(p.table(t).iter().all(|&v| v == 0.0), "a table starts at 0");
        let table = p.table_mut(t).iter_mut();
        table.for_each(|v| *v = (r.f() * 0.4 - 0.2) as f32);
    }
    let mut g = Params::zeros_of(d);
    let mut w = Work::default();
    let loss = net::loss_grad(Level::SCALAR, &c, &p, &x, &t, &mut w, &mut g).expect("a gradient");
    let p64: Vec<f64> = p.data.iter().map(|&v| f64::from(v)).collect();
    let l64 = loss64_of(&d, &c, &p64, &x, &t);
    assert!((f64::from(loss.total()) - l64).abs() <= 1e-5 * (1.0 + l64));
    let fd = |dir: &[f64]| {
        let at = |s: f64| {
            let q: Vec<f64> = p64.iter().zip(dir).map(|(p, d)| p + s * d).collect();
            loss64_of(&d, &c, &q, &x, &t)
        };
        (at(1e-6) - at(-1e-6)) / 2e-6
    };
    for t in [CARDS, OPTS] {
        let (at, width) = (p.table_at(t), d.tables()[t].1);
        let named: Vec<usize> = cards::rows(&d, t, &x).flatten().collect();
        assert!(named.len() >= 2, "table {t}: {named:?}");
        for row in 0..d.tables()[t].0 {
            let grad = &g.data[at + row * width..][..width];
            assert!(named.contains(&row) || grad.iter().all(|&v| v == 0.0));
        }
        for &row in named.iter().take(4) {
            for j in 0..3 {
                let mut dir = vec![0.0; p64.len()];
                let i = at + row * width + j * 4;
                dir[i] = 1.0;
                let (got, want) = (f64::from(g.data[i]), fd(&dir));
                let near = (got - want).abs() <= 2e-5 + 1e-3 * want.abs();
                assert!(near, "table {t} row {row}: {got} against {want}");
            }
        }
    }
    let dir: Vec<f64> = (0..p64.len()).map(|_| r.f() * 2.0 - 1.0).collect();
    let grad = g.data.iter().zip(&dir);
    let (got, want) = (grad.map(|(g, d)| f64::from(*g) * d).sum::<f64>(), fd(&dir));
    assert!((got - want).abs() <= 1e-3 * (1.0 + want.abs()), "{got} {want}");
    for lv in Level::detect().available() {
        let mut g2 = Params::zeros_of(d);
        net::loss_grad(lv, &c, &p, &x, &t, &mut w, &mut g2).expect("a gradient");
        assert_eq!(g2.digest(), g.digest(), "{}", lv.name());
    }
}

/// Bit-exact parity between `net::loss_grad_batch` / `net::forward_batch_eval`
/// and sample-by-sample `loss_grad` / `loss_grad_quant` / `forward` / `forward_quant`
/// across `cards=0` (`mlp/1`) and `rows/4` card tables (`mlp/2`), float and QAT.
#[test]
fn batched_forward_and_backward_match_single_sample_bits() {
    let mut r = Rng(91);
    let (ow, pw) = (usize::from(OBJECT2_W), usize::from(OPTION2_W));
    let mask = [true, false, true, false, true, true, false, true];
    let cases = [
        (Dims::V1, false),
        (Dims { emb: 12, hid: 20, cards: 64, opts: 32 }, true),
    ];
    for (d, keyed) in cases {
        let inputs: Vec<Input> = (0..6)
            .map(|idx| {
                let mut o = obs(10 + idx as u64, (idx % 3) as u8);
                if keyed {
                    for i in 0..usize::from(o.rows[2]) {
                        o.cells[ROWS_2.offset(2) + i * ow + 2] = [0, 900 + i as i32 / 3][i % 2];
                    }
                    (o.options[3 * pw + 1], o.options[3 * pw + 2]) = (LIBRARY_CARD, 77 + idx);
                }
                if idx == 5 { (o.n, o.options) = (0, Vec::new()); }
                if keyed { Input::keyed(&o.obs(), 4) } else { Input::new(&o.obs(), 4) }.expect("in")
            })
            .collect();
        let vs: Vec<Vec<f32>> = inputs.iter().enumerate().map(|(i, x)| {
            let mut v = shares(&mut r, x.seats);
            if i == 4 { v.iter_mut().for_each(|s| *s *= 0.5); }
            if i == 3 { Vec::new() } else { v }
        }).collect();
        let ps: Vec<Vec<f32>> = inputs.iter().enumerate().map(|(i, x)| {
            if matches!(i, 2 | 5) { Vec::new() } else { shares(&mut r, x.opts) }
        }).collect();
        let samples: Vec<Sample<'_>> = (0..inputs.len()).map(|i| Sample {
            input: &inputs[i],
            target: Target { value: &vs[i], policy: &ps[i], policy_mask: if i == 1 { &mask } else { &[] } },
        }).collect();
        let mut p = Params::init_of(d, 5);
        if keyed {
            for t in [CARDS, OPTS] {
                p.table_mut(t).iter_mut().for_each(|v| *v = (r.f() * 0.4 - 0.2) as f32);
            }
        }
        let q_owned = Quant::new(&p).expect("quant");
        let dense_len = p.dense_len();
        for quant in [false, true] {
            let (c, q) = (Config { quant, ..Config::default() }, quant.then_some(&q_owned));
            for lv in Level::detect().available() {
                let (mut g_ref, mut w_ref, mut l_ref) = (Params::zeros_of(d), Work::default(), Loss::default());
                for s in &samples {
                    let l = match q {
                        Some(q) => net::loss_grad_quant(lv, &c, q, s.input, &s.target, &mut w_ref, &mut g_ref),
                        None => net::loss_grad(lv, &c, &p, s.input, &s.target, &mut w_ref, &mut g_ref),
                    }.expect("ref grad");
                    (l_ref.value, l_ref.policy) = (l_ref.value + l.value, l_ref.policy + l.policy);
                }
                let (mut g_bat, mut w_bat) = (Params::zeros_of(d), Work::default());
                g_bat.data[..dense_len].fill(99.0);
                let l_bat = net::loss_grad_batch(lv, &c, (&p, q), &samples, &mut w_bat, &mut g_bat).expect("bat");
                assert_eq!((l_bat.value.to_bits(), l_bat.policy.to_bits()), (l_ref.value.to_bits(), l_ref.policy.to_bits()));
                assert!(g_bat.data.iter().zip(&g_ref.data).all(|(a, b)| a.to_bits() == b.to_bits()));
                // Stale dense grads are zeroed even when a shard has zero policy targets.
                let (mut g_nop, mut g_nop_ref) = (Params::zeros_of(d), Params::zeros_of(d));
                g_nop.data[..dense_len].fill(42.0);
                net::loss_grad_batch(lv, &c, (&p, q), &samples[2..3], &mut w_bat, &mut g_nop).expect("no-pol");
                match q {
                    Some(q) => net::loss_grad_quant(lv, &c, q, samples[2].input, &samples[2].target, &mut w_ref, &mut g_nop_ref),
                    None => net::loss_grad(lv, &c, &p, samples[2].input, &samples[2].target, &mut w_ref, &mut g_nop_ref),
                }.expect("no-pol ref");
                assert_eq!(g_nop.digest(), g_nop_ref.digest());
                // Eval forward parity (loss, policy logits, and stacked clamped activations).
                let mut eval_out = Vec::new();
                net::forward_batch_eval(lv, &c, (&p, q), &samples, &mut w_bat, |i, l, pol| {
                    eval_out.push((i, l, pol.to_vec()));
                }).expect("bat eval");
                let mut ref_clamped = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
                for (i, s) in samples.iter().enumerate() {
                    let l = match q {
                        Some(q) => net::forward_quant(lv, &c, q, s.input, &s.target, &mut w_ref),
                        None => net::forward(lv, &c, &p, s.input, &s.target, &mut w_ref),
                    }.expect("ref eval");
                    assert_eq!((eval_out[i].0, eval_out[i].1.value.to_bits(), eval_out[i].1.policy.to_bits()), (i, l.value.to_bits(), l.policy.to_bits()));
                    assert!(eval_out[i].2.len() == w_ref.policy.len() && eval_out[i].2.iter().zip(&w_ref.policy).all(|(a, b)| a.to_bits() == b.to_bits()));
                    for (dst, src) in ref_clamped.iter_mut().zip(w_ref.clamped()) { dst.extend_from_slice(src); }
                }
                for (a, b) in w_bat.clamped().iter().zip(&ref_clamped) {
                    assert!(a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()));
                }
            }
        }
    }
}

/// Bit-exact parity between G=4 tapered `net::loss_grad_super_batch` and per-shard
/// `net::loss_grad_batch` across `cards=0` (`Dims::V1`) and `rows/4` card tables,
/// float and QAT, empty/no-policy shards, and every available SIMD level.
#[test]
fn super_batch_matches_per_shard_batched_bits() {
    let mut r = Rng(137);
    let (ow, pw) = (usize::from(OBJECT2_W), usize::from(OPTION2_W));
    let mask = [true, false, true, false, true, true, false, true];
    let cases = [
        (Dims::V1, false),
        (Dims { emb: 12, hid: 20, cards: 64, opts: 32 }, true),
    ];
    // 4 shards over 6 samples: normal+masked, value-only (m_opt=0), empty (3..3), mixed+zero-opt.
    let bounds = [(0usize, 2usize), (2, 3), (3, 3), (3, 6)];
    for (d, keyed) in cases {
        let inputs: Vec<Input> = (0..6)
            .map(|idx| {
                let mut o = obs(30 + idx as u64, (idx % 3) as u8);
                if keyed {
                    for i in 0..usize::from(o.rows[2]) {
                        o.cells[ROWS_2.offset(2) + i * ow + 2] = [0, 700 + i as i32 / 3][i % 2];
                    }
                    (o.options[3 * pw + 1], o.options[3 * pw + 2]) = (LIBRARY_CARD, 55 + idx);
                }
                if idx == 5 { (o.n, o.options) = (0, Vec::new()); }
                if keyed { Input::keyed(&o.obs(), 4) } else { Input::new(&o.obs(), 4) }.expect("in")
            })
            .collect();
        let vs: Vec<Vec<f32>> = inputs.iter().enumerate().map(|(i, x)| {
            let mut v = shares(&mut r, x.seats);
            if i == 4 { v.iter_mut().for_each(|s| *s *= 0.5); }
            if i == 3 { Vec::new() } else { v }
        }).collect();
        let ps: Vec<Vec<f32>> = inputs.iter().enumerate().map(|(i, x)| {
            if matches!(i, 2 | 5) { Vec::new() } else { shares(&mut r, x.opts) }
        }).collect();
        let samples: Vec<Sample<'_>> = (0..inputs.len()).map(|i| Sample {
            input: &inputs[i],
            target: Target { value: &vs[i], policy: &ps[i], policy_mask: if i == 1 { &mask } else { &[] } },
        }).collect();
        let mut p = Params::init_of(d, 7);
        if keyed {
            for t in [CARDS, OPTS] {
                p.table_mut(t).iter_mut().for_each(|v| *v = (r.f() * 0.4 - 0.2) as f32);
            }
        }
        let (q_owned, dense_len) = (Quant::new(&p).expect("quant"), p.dense_len());
        for quant in [false, true] {
            let (c, q) = (Config { quant, ..Config::default() }, quant.then_some(&q_owned));
            for lv in Level::detect().available() {
                let (mut w_ref, mut ref_out) = (Work::default(), Vec::new());
                for &(a, b) in &bounds {
                    let mut g = Params::zeros_of(d);
                    let l = net::loss_grad_batch(lv, &c, (&p, q), &samples[a..b], &mut w_ref, &mut g).expect("ref");
                    ref_out.push((l, g));
                }
                let mut gs: Vec<Params> = (0..bounds.len()).map(|_| {
                    let mut g = Params::zeros_of(d);
                    g.data[..dense_len].fill(77.0);
                    g
                }).collect();
                let mut outs: Vec<ShardOut<'_>> = bounds.iter().zip(&mut gs).map(|(&(a, b), g)| ShardOut {
                    samples_start: a, samples_end: b, g, loss: Loss { value: 9.0, policy: 9.0 },
                }).collect();
                let mut w_sup = Work::default();
                net::loss_grad_super_batch(lv, &c, (&p, q), &samples, &mut outs, &mut w_sup).expect("super");
                for (sh, (l_ref, g_ref)) in outs.iter().zip(&ref_out) {
                    assert_eq!((sh.loss.value.to_bits(), sh.loss.policy.to_bits()), (l_ref.value.to_bits(), l_ref.policy.to_bits()));
                    assert!(sh.g.data.iter().zip(&g_ref.data).all(|(a, b)| a.to_bits() == b.to_bits()));
                }
                let mut g_np = Params::zeros_of(d);
                g_np.data[..dense_len].fill(33.0);
                let mut sh_np = [ShardOut { samples_start: 0, samples_end: 1, g: &mut g_np, loss: Loss::default() }];
                net::loss_grad_super_batch(lv, &c, (&p, q), &samples[2..3], &mut sh_np, &mut w_sup).expect("np");
                assert_eq!(sh_np[0].g.digest(), ref_out[1].1.digest());
                sh_np[0].g.data[..dense_len].fill(55.0);
                sh_np[0].samples_end = 0;
                net::loss_grad_super_batch(lv, &c, (&p, q), &[], &mut sh_np, &mut w_sup).expect("empty");
                assert!(sh_np[0].g.data[..dense_len].iter().all(|&v| v == 0.0));
            }
        }
    }
}
