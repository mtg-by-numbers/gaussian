//! Training steps: the same weights at threads 1, 3 and 8 and at every
//! level, a handful of samples overfit by Adam and by SGD, and a gradient
//! that is not finite refused with the weights unchanged.

gx_alloc::install!();

use gx_encode::rows::{ROWS_2, SEAT2_W};
use gx_infer::kit::fixed;
use gx_simd::Level;
use gx_train::Error;
use gx_train::batch::{self, BatchWork, SHARDS, Sample};
use gx_train::input::Input;
use gx_train::net::{Config, Target};
use gx_train::optim::{self, Adam, Optim, Sgd};
use gx_train::param::Params;

fn draw(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A seeded observation's input and its targets: most of each head's share
/// on one seat row and one option.
struct Owned {
    input: Input,
    value: Vec<f32>,
    policy: Vec<f32>,
}

fn sample(seed: u64) -> Owned {
    let mut x = fixed(&ROWS_2, (seed % 2) as u8);
    let mut r = seed;
    x.cells
        .iter_mut()
        .chain(&mut x.options)
        .filter(|c| **c != 0)
        .for_each(|c| *c = (draw(&mut r) % 17) as i32 - 1);
    // Eight options, so the policy target can be fit.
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

/// `steps` Adam steps on `xs` from seed 9's weights: the weights' digest and
/// each step's loss.
fn fit(
    lv: Level,
    xs: &[Owned],
    threads: usize,
    steps: usize,
    opt: &mut dyn Optim,
) -> (u64, Vec<f32>) {
    let (c, b) = (Config::default(), batch(xs));
    let mut p = Params::init(9);
    let losses = (0..steps)
        .map(|_| {
            batch::step(lv, &c, &mut p, &b, threads, opt)
                .expect("a step")
                .total()
        })
        .collect();
    (p.digest(), losses)
}

#[test]
fn weights_are_the_same_bits_at_threads_1_3_8_and_every_level() {
    // More samples than shards, so shards hold one or two.
    let xs: Vec<Owned> = (0..SHARDS as u64 + 7).map(|s| sample(100 + s)).collect();
    let want = fit(Level::SCALAR, &xs, 1, 3, &mut Adam::new(1e-3));
    for threads in [3, 8] {
        assert_eq!(
            fit(Level::SCALAR, &xs, threads, 3, &mut Adam::new(1e-3)),
            want,
            "threads {threads}"
        );
    }
    for lv in Level::detect().available() {
        assert_eq!(
            fit(lv, &xs, 3, 3, &mut Adam::new(1e-3)),
            want,
            "{}",
            lv.name()
        );
    }
    // Fewer samples than shards: most shards empty, the same promise.
    let few = fit(Level::SCALAR, &xs[..5], 1, 2, &mut Sgd::new(0.05, 0.9));
    assert_eq!(
        fit(Level::SCALAR, &xs[..5], 8, 2, &mut Sgd::new(0.05, 0.9)),
        few
    );
}

#[test]
fn a_handful_of_samples_is_overfit() {
    let xs: Vec<Owned> = (0..4).map(sample).collect();
    // The least loss there is: each target's entropy, averaged.
    let h = |t: &[f32]| -t.iter().map(|&p| p * p.ln()).sum::<f32>();
    let floor = xs.iter().map(|x| h(&x.value) + h(&x.policy)).sum::<f32>() / 4.0;
    for (name, opt) in [
        ("adam", &mut Adam::new(1e-2) as &mut dyn Optim),
        ("sgd", &mut Sgd::new(0.05, 0.9) as &mut dyn Optim),
    ] {
        let (_, l) = fit(Level::detect(), &xs, 4, 80, opt);
        let (first, last) = (l[0] - floor, l[l.len() - 1] - floor);
        assert!(
            last < 0.2 * first,
            "{name}: loss {first} to {last} over {floor}"
        );
    }
}

#[test]
fn a_gradient_that_is_not_finite_is_refused() {
    let xs: Vec<Owned> = (0..3).map(sample).collect();
    let (c, b) = (Config::default(), batch(&xs));
    let mut p = Params::init(9);
    p.data[5] = f32::NAN;
    let before = p.digest();
    for opt in [
        &mut Adam::new(1e-3) as &mut dyn Optim,
        &mut Sgd::new(0.1, 0.0),
    ] {
        let r = batch::step(Level::SCALAR, &c, &mut p, &b, 2, opt);
        assert!(matches!(r, Err(Error::NonFinite { .. })), "{r:?}");
        assert_eq!(p.digest(), before, "weights unchanged");
    }
    let mut g = Params::zeros();
    g.data[7] = f32::INFINITY;
    let mut q = Params::init(9);
    let r = Adam::new(1e-3).step(Level::SCALAR, &mut q, &g);
    assert_eq!(
        r,
        Err(Error::NonFinite {
            what: "gradient",
            index: 7
        })
    );
    assert_eq!(q, Params::init(9));
    assert!(
        batch::grad(Level::SCALAR, &c, &q, &[], 1).is_err(),
        "an empty batch"
    );
}

#[test]
fn head_averaging_does_not_dilute_missing_targets_and_is_thread_invariant() {
    let xs: Vec<Owned> = (0..4).map(|s| sample(200 + s)).collect();
    let (c, p) = (Config::default(), Params::init(9));
    // Full batch: all 4 have both targets.
    let full = batch(&xs);
    let (l_full, _) = batch::grad(Level::SCALAR, &c, &p, &full, 1).expect("full");
    // Mixed batch: first 4 have value only, next 4 (same inputs) have policy only.
    let mut mixed = Vec::new();
    for x in &xs {
        mixed.push(Sample {
            input: &x.input,
            target: Target {
                value: &x.value,
                policy: &[],
                policy_mask: &[],
            },
        });
    }
    for x in &xs {
        mixed.push(Sample {
            input: &x.input,
            target: Target {
                value: &[],
                policy: &x.policy,
                policy_mask: &[],
            },
        });
    }
    let mut bw1 = BatchWork::new(1);
    let l_mix = batch::grad_with(Level::SCALAR, &c, &p, &mixed, 1, &mut bw1).expect("mixed 1");
    assert!(
        (l_mix.value - l_full.value).abs() < 1e-5,
        "value diluted: {} vs {}",
        l_mix.value,
        l_full.value
    );
    assert!(
        (l_mix.policy - l_full.policy).abs() < 1e-5,
        "policy diluted: {} vs {}",
        l_mix.policy,
        l_full.policy
    );
    let want = (
        l_mix.value.to_bits(),
        l_mix.policy.to_bits(),
        bw1.grad.digest(),
    );
    for threads in [3, 8] {
        let mut bw = BatchWork::new(threads);
        // Run twice to exercise workspace reuse.
        for _ in 0..2 {
            let l = batch::grad_with(Level::SCALAR, &c, &p, &mixed, threads, &mut bw)
                .expect("mixed parallel");
            assert_eq!(
                (l.value.to_bits(), l.policy.to_bits(), bw.grad.digest()),
                want,
                "threads {threads}"
            );
        }
    }
}

#[test]
fn optim_validates_hyperparameters_overflow_and_clips_grad() {
    let mut p = Params::init(3);
    let before = p.digest();
    let g = Params::zeros();

    // Invalid Adam hyperparameters.
    let bad_adam = [
        Adam::new(0.0),
        Adam::new(-1e-3),
        Adam::new(f32::NAN),
        {
            let mut o = Adam::new(1e-3);
            o.b1 = 1.0;
            o
        },
        {
            let mut o = Adam::new(1e-3);
            o.b2 = -0.1;
            o
        },
        {
            let mut o = Adam::new(1e-3);
            o.eps = 0.0;
            o
        },
    ];
    for mut opt in bad_adam {
        assert!(matches!(
            opt.step(Level::SCALAR, &mut p, &g),
            Err(Error::Input(_))
        ));
        assert_eq!(p.digest(), before);
    }

    // Invalid SGD hyperparameters.
    for mut opt in [Sgd::new(0.0, 0.9), Sgd::new(0.1, 1.0), Sgd::new(0.1, -0.1)] {
        assert!(matches!(
            opt.step(Level::SCALAR, &mut p, &g),
            Err(Error::Input(_))
        ));
        assert_eq!(p.digest(), before);
    }

    // g * g overflow to inf is refused without modifying p or Adam's step count.
    let mut big = Params::zeros();
    big.data[2] = 1e20;
    let mut opt = Adam::new(1e-3);
    assert_eq!(
        opt.step(Level::SCALAR, &mut p, &big),
        Err(Error::NonFinite {
            what: "gradient squared",
            index: 2
        })
    );
    assert_eq!(p.digest(), before);
    assert_eq!(opt.t, 0);

    // clip_grad clips above max_norm and leaves below untouched.
    let mut g = Params::zeros();
    g.data[0] = 3.0;
    g.data[1] = 4.0;
    let n = optim::clip_grad(&mut g, 10.0).expect("no clip");
    assert!((n - 5.0).abs() < 1e-6);
    assert_eq!((g.data[0], g.data[1]), (3.0, 4.0));
    let n = optim::clip_grad(&mut g, 2.5).expect("clip");
    assert!((n - 5.0).abs() < 1e-6);
    assert!((g.data[0] - 1.5).abs() < 1e-6 && (g.data[1] - 2.0).abs() < 1e-6);
    assert!(matches!(
        optim::clip_grad(&mut g, -1.0),
        Err(Error::Input(_))
    ));
    assert!(matches!(
        optim::clip_grad(&mut g, f32::NAN),
        Err(Error::Input(_))
    ));
}

#[test]
fn corpus_files_in_and_loaders_read_zstd_gxtrain_identically() {
    use gx_log::game::End;
    use gx_log::train::{Cand, Decision, Ending, Header, Shape, Writer};
    use gx_train::corpus;

    let shape = |b: &gx_encode::schema::Block| Shape {
        name: b.name.to_owned(),
        width: b.width() as u16,
        max: b.rows.max() as u16,
    };
    let h = Header {
        commit: "test".to_owned(),
        cards: "test".to_owned(),
        label: "search".to_owned(),
        record: 0,
        encoder: ROWS_2.name.to_owned(),
        hash: ROWS_2.hash(),
        seats: 4,
        one: 65_536,
        blocks: ROWS_2.blocks.iter().map(shape).collect(),
        options: shape(&ROWS_2.options),
    };
    let x = fixed(&ROWS_2, 0);
    let mut raw = Vec::new();
    gx_log::train::header(&h, &mut raw);
    let mut w = Writer::default();
    let d = Decision {
        at: 0,
        turn: 1,
        seat: 0,
        choice: 0,
        rows: &x.rows,
        cells: &x.cells,
        options: &x.options,
        cands: &[Cand {
            option: 0,
            visits: 10,
            prior: 65_536,
            q: 16_384,
        }],
        value: &[16_384; 4],
    };
    w.sample(&h, &d).expect("sample");
    w.finish(
        &h,
        &Ending {
            seed: 1,
            rotation: 0,
            end: End::Over,
            turn: 2,
            place2: vec![2, 4, 4, 4],
            shares: vec![65_536, 0, 0, 0],
            left: vec![0, 2, 2, 2],
        },
        &mut raw,
    )
    .expect("finish");

    let dir = std::env::temp_dir().join(format!("gx_train_zst_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let raw_path = dir.join("01_raw.gxtrain");
    let zst_path = dir.join("02_comp.gxtrain.zst");
    std::fs::write(&raw_path, &raw).expect("write raw");
    let zst = gx_log::train::compress(&raw).expect("compress");
    assert!(zst.len() < raw.len());
    std::fs::write(&zst_path, &zst).expect("write zst");
    std::fs::write(dir.join("ignore.txt"), b"skip").expect("write txt");

    assert_eq!(
        corpus::files_in(&dir).expect("files_in"),
        vec![raw_path.clone(), zst_path.clone()]
    );
    let c_raw = corpus::load(&[raw_path], None).expect("load raw");
    let c_zst = corpus::load(std::slice::from_ref(&zst_path), None).expect("load zst");
    assert_eq!(c_raw.records, c_zst.records);

    let mut streamed = Vec::new();
    corpus::stream_games(&[zst_path], |_, _, g| -> Result<(), ()> {
        streamed.extend_from_slice(g);
        Ok(())
    })
    .expect("stream zst");
    assert_eq!(streamed, c_raw.records);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn adam_step_ranges_matches_full_step_bits_at_every_level() {
    let dims = gx_infer::mlp::Dims {
        emb: 32,
        hid: 64,
        cards: 16,
        opts: 16,
    };
    let mut g = Params::zeros_of(dims);
    let dense = g.dense_len();
    for (i, v) in g.data[..dense].iter_mut().enumerate() {
        *v = ((i % 13) as f32 - 6.0) * 1e-3;
    }
    let active = [dense..dense + 32, dense + 64..dense + 96];
    for r in &active {
        for (i, v) in g.data[r.clone()].iter_mut().enumerate() {
            *v = ((i % 7) as f32 - 3.0) * 1e-3;
        }
    }
    let mut p_ref = Params::init_of(dims, 5);
    let mut opt_ref = Adam::new(1e-3);
    opt_ref.weight_decay = 1e-2;
    for _ in 0..3 {
        opt_ref.step(Level::SCALAR, &mut p_ref, &g).expect("ref");
    }
    for lv in Level::detect().available() {
        let mut p = Params::init_of(dims, 5);
        let mut opt = Adam::new(1e-3);
        opt.weight_decay = 1e-2;
        for _ in 0..3 {
            opt.step_ranges(lv, &mut p, &g, dense, &active)
                .expect("ranges");
        }
        assert_eq!(p.digest(), p_ref.digest(), "{}", lv.name());
    }
}
