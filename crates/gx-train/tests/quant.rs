//! Quantisation-aware training: each layer's scale holds its weights, the
//! rounded weights sit within half a step of the float ones, the integer
//! forward pass stays near the float one, and a seeded run through it gives
//! one pinned weight digest at threads 1, 3 and 8 and at every level; its
//! export loads, passes the kit with its goldens at every level and has a
//! pinned file digest, and the agreement report holds the integer pass to
//! the loaded net.

gx_alloc::install!();

use gx_encode::rows::{ROWS_2, SEAT2_W};
use gx_infer::file::fnv;
use gx_infer::kit::{self, check, fixed};
use gx_simd::Level;
use gx_train::batch::{self, SHARDS, Sample};
use gx_train::export::{self, agreement, export};
use gx_train::input::Input;
use gx_train::net::{self, Config, Target, Work};
use gx_train::optim::Adam;
use gx_train::param::{Layer, Params};
use gx_train::quant::{POLICY_SHIFT, Quant};

/// A seeded run's weights (seed 9, 71 samples, 4 Adam steps under
/// [`Config::quant`]): a change is a change of the trainer's arithmetic, its
/// rounding or the integer net, and says so.
const DIGEST: u64 = 0xa7a3_194a_948d_28cd;

const ALL: [Layer; 6] = [
    Layer::Obj,
    Layer::Seat,
    Layer::Trunk,
    Layer::Value,
    Layer::Option,
    Layer::Policy,
];

fn draw(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

struct Owned {
    obs: kit::Owned,
    input: Input,
    value: Vec<f32>,
    policy: Vec<f32>,
}

/// A seeded observation (eight options, seat ids in order) and peaked
/// targets.
fn sample(seed: u64) -> Owned {
    let mut x = fixed(&ROWS_2, (seed % 2) as u8);
    let mut r = seed;
    x.cells
        .iter_mut()
        .chain(&mut x.options)
        .filter(|c| **c != 0)
        .for_each(|c| *c = (draw(&mut r) % 17) as i32 - 1);
    x.n = 8;
    x.options.truncate(ROWS_2.option_cells(8));
    for s in 0..usize::from(x.rows[1]) {
        x.cells[ROWS_2.offset(1) + s * usize::from(SEAT2_W)] = s as i32;
    }
    let input = Input::new(&x.obs(), 4).expect("an input");
    let peaked = |n: usize, at: usize| {
        let rest = 0.2 / n as f32;
        (0..n)
            .map(|i| if i == at { 0.8 + rest } else { rest })
            .collect::<Vec<f32>>()
    };
    let value = peaked(input.seats, (draw(&mut r) as usize) % input.seats);
    let policy = peaked(input.opts, (draw(&mut r) as usize) % input.opts);
    Owned {
        obs: x,
        input,
        value,
        policy,
    }
}

fn batch(xs: &[Owned]) -> Vec<Sample<'_>> {
    xs.iter()
        .map(|x| Sample {
            input: &x.input,
            target: Target {
                value: &x.value,
                policy: &x.policy,
                policy_mask: &[],
            },
        })
        .collect()
}

#[test]
fn each_scale_holds_its_layers_weights_within_half_a_step() {
    let p = Params::init(9);
    let q = Quant::new(&p).expect("rounds");
    assert_eq!(Quant::new(&p).expect("again").deq, q.deq, "one rounding");
    for l in ALL {
        let (ql, (w, b), (dw, db)) = (q.layer(l), p.layer(l), q.deq.layer(l));
        let s = ql.scale;
        let most = ql.w.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
        match l {
            Layer::Policy => assert_eq!(ql.shift, POLICY_SHIFT),
            Layer::Value => assert!(ql.shift <= 24 && most > 63, "{l:?}: {most}"),
            _ => {
                assert!((1..=62).contains(&ql.shift) && ql.mult < 1 << 15);
                assert_eq!(s * 2f64.powi(i32::from(ql.shift)), f64::from(ql.mult));
                assert!(most > 63, "{l:?}: the scale wastes a bit ({most})");
            }
        }
        for (i, (&v, &d)) in w.iter().zip(dw).enumerate() {
            let clipped = f64::from(v.abs()) > 127.5 * s;
            let err = (f64::from(v) - f64::from(d)).abs();
            assert!(
                clipped || err <= 0.5 * s * (1.0 + 1e-6),
                "{l:?} {i}: {v} to {d}"
            );
            assert_ne!(ql.w[i], i8::MIN);
        }
        for (&v, &d) in b.iter().zip(db) {
            assert!((f64::from(v) - f64::from(d)).abs() <= 0.5 * s / 127.0 * (1.0 + 1e-6) + 1e-9);
        }
    }
    // Weights of 0 round to 0 at a valid scale, without clipping biases.
    let mut z_p = Params::zeros();
    z_p.layer_mut(Layer::Obj).1.fill(0.5);
    let z = Quant::new(&z_p).expect("zeros");
    assert!(z.layers.iter().all(|l| l.w.iter().all(|&v| v == 0)));
    let obj_q = z.layer(Layer::Obj);
    assert_eq!((obj_q.mult, obj_q.shift, obj_q.scale), (1, 1, 0.5));
    for &b in z.deq.layer(Layer::Obj).1 {
        assert!((b - 0.5).abs() < 0.01, "zero-weight bias clipped: {b}");
    }
    let mut bad = Params::init(1);
    bad.data[3] = f32::NAN;
    assert!(Quant::new(&bad).is_err(), "a weight that is not finite");
}

#[test]
fn the_integer_forward_pass_stays_near_the_float_one() {
    let (c, p) = (Config::default(), Params::init(9));
    let q = Quant::new(&p).expect("rounds");
    let (mut wf, mut wq) = (Work::default(), Work::default());
    let mut worst = (0.0f32, 0.0f32);
    for seed in 0..8 {
        let x = sample(seed);
        let t = Target::default();
        net::forward(Level::SCALAR, &c, &p, &x.input, &t, &mut wf).expect("float");
        net::forward_quant(Level::SCALAR, &c, &q, &x.input, &t, &mut wq).expect("quant");
        let d = |a: &[f32], b: &[f32]| {
            a.iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max)
        };
        worst.0 = worst.0.max(d(&wf.shares, &wq.shares));
        worst.1 = worst.1.max(d(&wf.policy, &wq.policy));
        for lv in Level::detect().available() {
            let mut w = Work::default();
            net::forward_quant(lv, &c, &q, &x.input, &t, &mut w).expect("quant");
            assert_eq!(
                (&w.shares, &w.policy),
                (&wq.shares, &wq.policy),
                "{}",
                lv.name()
            );
        }
    }
    println!(
        "quant: share diff {} policy logit diff {}",
        worst.0, worst.1
    );
    assert!(worst.0 < 0.05 && worst.1 < 0.5, "{worst:?}");
}

/// `steps` Adam steps under [`Config::quant`] from seed 9's weights: the
/// digest and each step's loss.
fn fit(lv: Level, xs: &[Owned], threads: usize, steps: usize) -> (u64, Vec<f32>) {
    let (p, losses) = train(lv, xs, threads, steps);
    (p.digest(), losses)
}

/// [`fit`]'s weights and losses.
fn train(lv: Level, xs: &[Owned], threads: usize, steps: usize) -> (Params, Vec<f32>) {
    let c = Config {
        quant: true,
        ..Config::default()
    };
    let (b, mut p, mut opt) = (batch(xs), Params::init(9), Adam::new(1e-2));
    let losses = (0..steps)
        .map(|_| {
            batch::step(lv, &c, &mut p, &b, threads, &mut opt)
                .expect("a step")
                .total()
        })
        .collect();
    (p, losses)
}

#[test]
fn a_seeded_run_gives_one_pinned_digest_at_any_thread_count_and_level() {
    let xs: Vec<Owned> = (0..SHARDS as u64 + 7).map(|s| sample(100 + s)).collect();
    let want = fit(Level::SCALAR, &xs, 1, 4);
    println!("digest {:#018x} losses {:?}", want.0, want.1);
    assert_eq!(want.0, DIGEST, "the pinned weight digest: {:#018x}", want.0);
    for threads in [3, 8] {
        assert_eq!(
            fit(Level::SCALAR, &xs, threads, 4),
            want,
            "threads {threads}"
        );
    }
    for lv in Level::detect().available() {
        assert_eq!(fit(lv, &xs, 3, 4), want, "{}", lv.name());
    }
    assert_ne!(
        want.0,
        {
            let (b, mut p) = (batch(&xs), Params::init(9));
            let mut opt = Adam::new(1e-2);
            for _ in 0..4 {
                batch::step(Level::SCALAR, &Config::default(), &mut p, &b, 1, &mut opt)
                    .expect("float step");
            }
            p.digest()
        },
        "the integer forward pass trains other weights than the float one"
    );
}

#[test]
fn a_handful_of_samples_is_fit_through_the_integer_net() {
    let xs: Vec<Owned> = (0..4).map(sample).collect();
    let h = |t: &[f32]| -t.iter().map(|&p| p * p.ln()).sum::<f32>();
    let floor = xs.iter().map(|x| h(&x.value) + h(&x.policy)).sum::<f32>() / 4.0;
    let (_, l) = fit(Level::detect(), &xs, 4, 80);
    let (first, last) = (l[0] - floor, l[l.len() - 1] - floor);
    assert!(last < 0.3 * first, "loss {first} to {last} over {floor}");
}

/// The seeded run's exported file (net `tr2-seeded`, four seats): FNV-1a
/// 64 of its bytes, `GOLD` included.
const FILE: u64 = 0x84cb_f791_470d_6fe3;

fn quant() -> Config {
    Config {
        quant: true,
        ..Config::default()
    }
}

#[test]
fn the_exported_net_loads_and_passes_the_kit_with_its_goldens_at_every_level() {
    let xs: Vec<Owned> = (0..SHARDS as u64 + 7).map(|s| sample(100 + s)).collect();
    let (p, _) = train(Level::SCALAR, &xs, 4, 4);
    let q = Quant::new(&p).expect("rounds");
    let b = export(&q, &quant(), "tr2-seeded", 4).expect("exports");
    println!("file {:#018x}, {} bytes", fnv(&b), b.len());
    assert_eq!(fnv(&b), FILE, "the pinned file digest: {:#018x}", fnv(&b));
    let more: Vec<_> = xs[..6].iter().map(|x| x.obs.obs()).collect();
    for lv in Level::detect().available() {
        let m = export::load(&b, lv).expect("loads");
        let i = m.info();
        assert_eq!((i.arch.as_str(), i.major, i.front), ("mlp", 1, 1));
        assert_eq!(
            (i.encoder.as_str(), i.encoder_hash),
            ("rows/2", ROWS_2.hash())
        );
        assert_eq!(
            (i.name.as_str(), i.heads[0].len, i.exact),
            ("tr2-seeded", 4, true)
        );
        assert_eq!(
            i.gold,
            Some(kit::gold(m.as_ref(), &ROWS_2).expect("digests"))
        );
        let r = check(m.as_ref(), &ROWS_2, &more).expect("passes the kit");
        assert!(
            r.gold && r.rotations > 0 && r.batches == 2,
            "{}: {r:?}",
            lv.name()
        );
    }
    assert_eq!(export(&q, &quant(), "tr2-seeded", 4).expect("again"), b);
    for seats in [0, 9] {
        assert!(export(&q, &quant(), "x", seats).is_err(), "{seats} seats");
    }
}

#[test]
fn the_integer_pass_agrees_with_the_loaded_net_and_the_float_pass_is_reported() {
    let xs: Vec<Owned> = (0..SHARDS as u64 + 7).map(|s| sample(100 + s)).collect();
    let (p, _) = train(Level::SCALAR, &xs, 4, 4);
    let b = export(&Quant::new(&p).expect("rounds"), &quant(), "tr2", 4).expect("exports");
    let m = export::load(&b, Level::detect()).expect("loads");
    let held: Vec<Owned> = (0..64).map(|s| sample(500 + s)).collect();
    let mut obs: Vec<_> = held.iter().map(|x| x.obs.obs()).collect();
    let fixed = [fixed(&ROWS_2, 0), fixed(&ROWS_2, 1)];
    obs.extend(fixed.iter().map(|x| x.obs()));
    let lv = Level::detect();
    let qa = agreement(lv, &quant(), &p, true, m.as_ref(), &obs).expect("integer pass");
    let fa = agreement(lv, &quant(), &p, false, m.as_ref(), &obs).expect("float pass");
    println!("integer pass: {qa}\nfloat pass:   {fa}");
    assert_eq!(qa.observations, 66);
    assert_eq!(
        qa.argmax_same, qa.decisions,
        "the same logits order the same"
    );
    assert!(qa.share_max < 256.0, "only softmax_q16's table: {qa}");
    assert!(
        fa.share_max >= qa.share_mean && fa.argmax_same * 2 >= fa.decisions,
        "{fa}"
    );
}

#[test]
fn large_policy_weights_use_dynamic_shift_and_match_integer_net() {
    let mut p = Params::init(9);
    let (pw, _) = p.layer_mut(Layer::Policy);
    for v in pw.iter_mut() {
        *v *= 20.0;
    }
    let q = Quant::new(&p).expect("rounds");
    let ql = q.layer(Layer::Policy);
    assert!(
        ql.shift < POLICY_SHIFT && ql.shift >= 6,
        "expected dynamic policy shift < {POLICY_SHIFT}, got {}",
        ql.shift
    );
    // No weight should clip at the dynamic shift.
    for (&v, &d) in p
        .layer(Layer::Policy)
        .0
        .iter()
        .zip(q.deq.layer(Layer::Policy).0)
    {
        let err = (f64::from(v) - f64::from(d)).abs();
        assert!(
            err <= 0.5 * ql.scale * (1.0 + 1e-6),
            "clipped policy weight {v} -> {d} (scale {})",
            ql.scale
        );
    }
    let b = export(&q, &quant(), "dyn-pol", 4).expect("exports");
    let m = export::load(&b, Level::detect()).expect("loads");
    let held: Vec<Owned> = (0..16).map(|s| sample(700 + s)).collect();
    let obs: Vec<_> = held.iter().map(|x| x.obs.obs()).collect();
    let r = check(m.as_ref(), &ROWS_2, &obs[..4]).expect("kit");
    assert!(r.gold && r.rotations > 0);
    let qa = agreement(Level::detect(), &quant(), &p, true, m.as_ref(), &obs).expect("agree");
    assert_eq!(
        qa.argmax_same, qa.decisions,
        "dynamic policy shift argmax mismatch: {qa}"
    );
    // Verify warm-start from the exported gxnet/2 file recovers the same dequantised weights.
    let ck = gx_train::init::from_net(&b).expect("from_net");
    for (&a, &b) in ck
        .params
        .layer(Layer::Policy)
        .0
        .iter()
        .zip(q.deq.layer(Layer::Policy).0)
    {
        assert!((a - b).abs() < 1e-5, "from_net policy mismatch: {a} vs {b}");
    }
}

#[test]
fn refresh_and_stacked_qat_match_reference_bits_at_every_level() {
    use gx_train::quant::{self, QScratch, StackedOut};
    let (p1, p2) = (Params::init(9), Params::init(11));
    let qn = Quant::new(&p2).expect("new");
    let grid = |n, s| (0..n).map(|i| ((i * s) % 128) as f32 / 127.0).collect::<Vec<_>>();
    let x_f = grid(2 * gx_infer::mlp::OBJ, 37);
    let x_t = grid(4 * p2.dims.dense()[Layer::Trunk as usize].0, 19);
    let (mut yr, mut mr, mut ir) = (vec![0.0; 2 * p2.dims.emb], vec![false; 2 * p2.dims.emb], vec![]);
    qn.act(Level::SCALAR, Layer::Obj, &x_f, 2, &mut yr, &mut mr).expect("act");
    quant::ints(&yr, &mut ir);
    let (mut ytr, mut mtr, mut zr) = (vec![0.0; 4 * p2.dims.hid], vec![false; 4 * p2.dims.hid], vec![0.0; 4]);
    qn.act(Level::SCALAR, Layer::Trunk, &x_t, 4, &mut ytr, &mut mtr).expect("trunk");
    qn.logits(Level::SCALAR, Layer::Value, &ytr, 4, &mut zr).expect("logits");
    for lv in Level::detect().available() {
        let mut q = Quant::new(&p1).expect("init");
        q.refresh_at(lv, &p2, true, None).expect("refresh_at");
        assert_eq!(q.deq.digest(), qn.deq.digest(), "{}", lv.name());
        let (mut ql, mut dw, mut db) = (q.layers[0].clone(), vec![], vec![]);
        Quant::refresh_layer_into(lv, &p2, 0, &mut ql, &mut dw, &mut db).expect("layer_into");
        assert_eq!((ql.w, ql.bias, ql.mult, ql.shift), (qn.layers[0].w.clone(), qn.layers[0].bias.clone(), qn.layers[0].mult, qn.layers[0].shift));
        assert_eq!((dw.as_slice(), db.as_slice()), qn.deq.layer(Layer::Obj));
        let (mut y, mut mk, mut iv, mut sc) = (vec![0.0; yr.len()], vec![false; mr.len()], vec![], QScratch::default());
        let out = StackedOut { y: &mut y, mask: &mut mk, ints: Some(&mut iv) };
        q.act_stacked(lv, Layer::Obj, (&x_f, 2), out, &mut sc, |_| Ok(())).expect("stacked");
        assert_eq!((&y, &mk, &iv), (&yr, &mr, &ir));
        let (mut yt, mut mt, mut z) = (vec![0.0; ytr.len()], vec![false; mtr.len()], vec![0.0; 4]);
        let out = StackedOut { y: &mut yt, mask: &mut mt, ints: None };
        q.act_stacked(lv, Layer::Trunk, (&x_t, 4), out, &mut sc, |_| Ok(())).expect("trunk_s");
        q.logits_from_last_u8(lv, Layer::Value, 4, &mut z, &mut sc).expect("logits_last");
        assert_eq!((&yt, &mt, &z), (&ytr, &mtr, &zr));
    }
}
