//! The corpus: `gxtrain/1` files read cold and from the dense cache give the
//! same records, each one's observation the one recorded; a cache that is
//! corrupt is rebuilt; a torn file, another encoder or schema hash, and a
//! file of other seats are refused by name. A fit gives one weight digest
//! cold or cached, at threads 1, 3 and 8 and at every level (`GX_SIMD=scalar`
//! is `Level::SCALAR`); its export loads and passes the kit; the held-out
//! split goes by game, the shuffle by seed and epoch, and each target is its
//! record's. A warm start (`gx_train::init`): the float checkpoint round
//! trips to the bit, a net file reads back as the trainer's own dequantised
//! weights, a fit from either gives one digest at every thread count and
//! level, an init of another architecture, seats or shifts is refused by
//! name, and a corpus of several run directories is their files in order.

gx_alloc::install!();

use gx_encode::rows::{ROWS_2, SEAT2_W};
use gx_infer::kit;
use gx_infer::kit::{Owned, fixed};
use gx_infer::mlp::{Dims, ENCODER};
use gx_log::game::End;
use gx_log::train::{self as rec, Cand, Decision, Ending, Header, Refused, Shape, Writer};
use gx_simd::Level;
use gx_train::corpus::{self, Corpus, Why};
use gx_train::export;
use gx_train::fit::{self, Data, Epoch, LrDecay, Policy, Settings, Value};
use gx_train::init::{self, InitError};
use gx_train::net::Config;
use gx_train::param::{Layer, Params};
use gx_train::quant::Quant;
use std::path::PathBuf;

const POT: u64 = 65_536;

fn draw(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// A fresh scratch directory: Bazel's `TEST_TMPDIR`, else Cargo's.
fn scratch(name: &str) -> PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(Into::into))
        .map_or_else(std::env::temp_dir, PathBuf::from);
    let d = base.join(format!("gx-train-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a scratch directory");
    d
}

fn header(encoder: &str, hash: u64, seats: u8) -> Header {
    let shape = |b: &gx_encode::schema::Block| Shape {
        name: b.name.to_owned(),
        width: b.width() as u16,
        max: b.rows.max() as u16,
    };
    Header {
        commit: "test".to_owned(),
        cards: "none".to_owned(),
        label: "fixture".to_owned(),
        record: 0,
        encoder: encoder.to_owned(),
        hash,
        seats,
        one: POT,
        blocks: ROWS_2.blocks.iter().map(shape).collect(),
        options: shape(&ROWS_2.options),
    }
}

/// A seeded observation: eight options, seat ids in order.
fn observation(seed: u64) -> Owned {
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
    x
}

/// A `gxtrain/1` file of `games` games from `first`, five samples each, and
/// the observations written, in order.
fn file(h: &Header, first: u64, games: u64) -> (Vec<u8>, Vec<Owned>) {
    let (mut out, mut w, mut xs) = (Vec::new(), Writer::default(), Vec::new());
    rec::header(h, &mut out);
    let seats = usize::from(h.seats);
    for g in first..first + games {
        let mut r = g * 1_000;
        for i in 0..5u64 {
            let x = observation(g * 31 + i);
            let cands: Vec<Cand> = (0..3)
                .map(|k| Cand {
                    option: (draw(&mut r) % 8) as u16,
                    visits: (draw(&mut r) % 40) as u32 + u32::from(k == 0),
                    prior: (POT / 3) as u32,
                    q: (draw(&mut r) % POT) as i64 - 1_000,
                })
                .collect();
            let value: Vec<i64> = (0..seats).map(|_| (draw(&mut r) % POT) as i64).collect();
            let d = Decision {
                at: i * 3,
                turn: 1 + i as u32,
                seat: (g % 4) as u8 % h.seats,
                choice: cands[0].option,
                rows: &x.rows,
                cells: &x.cells,
                options: &x.options,
                cands: &cands,
                value: &value,
            };
            w.sample(h, &d).expect("a sample that fits");
            xs.push(x);
        }
        let win = (g % 4) as usize % seats;
        let end = Ending {
            seed: g,
            rotation: (g % 4) as u8,
            end: End::Over,
            turn: 9,
            place2: (0..seats).map(|s| if s == win { 2 } else { 5 }).collect(),
            shares: (0..seats).map(|s| if s == win { POT } else { 0 }).collect(),
            left: vec![0; seats],
        };
        w.finish(h, &end, &mut out).expect("a game");
    }
    (out, xs)
}

/// Two files of the fixture corpus, written under `dir`.
fn corpus_files(dir: &std::path::Path) -> (Vec<PathBuf>, Vec<Owned>) {
    let h = header(ENCODER, ROWS_2.hash(), 4);
    let (mut paths, mut all) = (Vec::new(), Vec::new());
    for (i, (first, games)) in [(1, 3), (10, 2)].into_iter().enumerate() {
        let (b, xs) = file(&h, first, games);
        let p = dir.join(format!("run{i}.gxtrain"));
        std::fs::write(&p, b).expect("a corpus file");
        paths.push(p);
        all.extend(xs);
    }
    (paths, all)
}

#[test]
fn cold_and_cached_reads_give_the_same_records() {
    let dir = scratch("cache");
    let (paths, xs) = corpus_files(&dir);
    let cache = dir.join("cache");
    let cold = corpus::load(&paths, Some(&cache)).expect("a cold read");
    assert!(!cold.cached);
    assert_eq!((cold.seats, cold.one, cold.records.len()), (4, POT, 25));
    for (r, x) in cold.records.iter().zip(&xs) {
        assert_eq!(&r.obs(), x, "the observation recorded");
        assert_eq!(r.visits.len(), 8);
        assert_eq!(r.cand.len(), 8);
        assert!(r.cand.iter().any(|&c| c));
    }
    let warm = corpus::load(&paths, Some(&cache)).expect("a cached read");
    assert!(warm.cached);
    assert_eq!(warm.records, cold.records);
    assert_eq!((warm.key, &warm.digests), (cold.key, &cold.digests));
    assert_eq!(
        corpus::load(&paths, None).expect("no cache").records,
        cold.records
    );

    // Another order is another corpus: another key, read cold.
    let swapped = [paths[1].clone(), paths[0].clone()];
    let other = corpus::load(&swapped, Some(&cache)).expect("a read");
    assert!(!other.cached && other.key != cold.key);

    // A corrupt cache is read cold and written again.
    let at = cache.join(format!("{:016x}.gxtc", cold.key));
    let mut b = std::fs::read(&at).expect("the cache file");
    let mid = b.len() / 2;
    b[mid] ^= 1;
    std::fs::write(&at, &b).expect("a corrupt cache");
    let again = corpus::load(&paths, Some(&cache)).expect("a read");
    assert!(!again.cached);
    assert_eq!(again.records, cold.records);
    assert!(corpus::load(&paths, Some(&cache)).expect("a read").cached);
    assert_eq!(corpus::decode(&b, cold.key, &cold.digests), None);
}

#[test]
fn a_torn_or_foreign_file_is_refused_by_name() {
    let dir = scratch("refused");
    let (paths, _) = corpus_files(&dir);
    let cache = dir.join("cache");

    let mut b = std::fs::read(&paths[1]).expect("a file");
    b.truncate(b.len() - 5);
    std::fs::write(&paths[1], &b).expect("a torn file");
    let e = corpus::load(&paths, Some(&cache)).expect_err("torn");
    assert_eq!(e.path, paths[1]);
    assert!(matches!(e.why, Why::Torn(n) if n > 5), "{e}");
    assert!(e.to_string().contains("torn tail"), "{e}");

    let write = |name: &str, h: &Header| {
        let p = dir.join(name);
        std::fs::write(&p, file(h, 1, 1).0).expect("a file");
        vec![paths[0].clone(), p]
    };
    let ours = ROWS_2.hash();
    let e = corpus::load(&write("hash.gxtrain", &header(ENCODER, ours ^ 1, 4)), None)
        .expect_err("another schema hash");
    assert_eq!(
        e.why,
        Why::Record(Refused::Hash {
            record: ours ^ 1,
            ours
        })
    );
    assert!(e.to_string().contains("schema hash"), "{e}");
    let e = corpus::load(&write("name.gxtrain", &header("rows/1", ours, 4)), None)
        .expect_err("another encoder");
    assert!(matches!(e.why, Why::Record(Refused::Encoder { .. })), "{e}");
    let e = corpus::load(&write("seats.gxtrain", &header(ENCODER, ours, 3)), None)
        .expect_err("other seats");
    assert_eq!(e.why, Why::Mixed("seats"));
    let e = corpus::load(&[dir.join("absent.gxtrain")], None).expect_err("no file");
    assert!(matches!(e.why, Why::Io(_)), "{e}");
}

/// A small fit's settings: two epochs, the second through the integer net.
fn small() -> Settings {
    Settings {
        epochs: 2,
        float_epochs: 1,
        batch: 8,
        lr: 3e-3,
        holdout: 0.2,
        ..Settings::default()
    }
}

/// The weights' digest of `small()` over `c` at `lv` on `threads` threads,
/// and each epoch's report.
fn digest(lv: Level, c: &Corpus, threads: usize) -> (u64, Vec<Epoch>) {
    let s = Settings { threads, ..small() };
    let d = Data::new(c, &s).expect("inputs");
    let mut epochs = Vec::new();
    let p = fit::fit(lv, &s, &d, &mut |e| epochs.push(*e)).expect("a fit");
    (p.digest(), epochs)
}

/// The fixture corpus's weights under `small()` (candidate-masked default):
/// a change is a change of the corpus reading, the targets, the split, the
/// shuffle or the trainer.
const FIT: u64 = 0x5667_6c5e_17e4_6b9b;

/// The fixture corpus's weights without candidate masking (unmarked or all
/// rows marked): pinned to today's unmasked digest bit for bit.
const FIT_UNMASKED: u64 = 0x7d5a_cf81_44b1_5bdf;

#[test]
fn a_fit_gives_one_digest_cold_or_cached_at_threads_1_3_8_and_every_level() {
    let dir = scratch("fit");
    let (paths, _) = corpus_files(&dir);
    let cache = dir.join("cache");
    let cold = corpus::load(&paths, Some(&cache)).expect("cold");
    let warm = corpus::load(&paths, Some(&cache)).expect("cached");
    assert!(!cold.cached && warm.cached);
    let want = digest(Level::SCALAR, &cold, 1);
    println!("digest {:#018x} epochs {:?}", want.0, want.1);
    assert_eq!(want.0, FIT, "the pinned fit digest: {:#018x}", want.0);
    assert_eq!(want.1.len(), 2);
    assert!(!want.1[0].quant && want.1[1].quant);
    assert_eq!(digest(Level::SCALAR, &warm, 1), want, "cached");
    for threads in [3, 8] {
        assert_eq!(
            digest(Level::SCALAR, &warm, threads),
            want,
            "threads {threads}"
        );
    }
    for lv in Level::detect().available() {
        assert_eq!(digest(lv, &cold, 3), want, "{}", lv.name());
    }
    // Unmarked, all-marked, and cand_mask=false all match FIT_UNMASKED bit for bit.
    let fit_d = |c: &Corpus, cand_mask| {
        let s = Settings { cand_mask, ..small() };
        fit::fit(Level::SCALAR, &s, &Data::new(c, &s).expect("d"), &mut |_| {})
            .expect("fit")
            .digest()
    };
    assert_eq!(fit_d(&cold, false), FIT_UNMASKED);
    let mut alt = cold;
    alt.records.iter_mut().for_each(|r| r.cand.clear());
    assert_eq!(fit_d(&alt, true), FIT_UNMASKED);
    alt.records.iter_mut().for_each(|r| r.cand = vec![true; usize::from(r.n)]);
    assert_eq!(fit_d(&alt, true), FIT_UNMASKED);

    // The export loads, passes the kit, and the integer pass is the net to
    // softmax_q16's table.
    let s = small();
    let d = Data::new(&warm, &s).expect("inputs");
    let p = fit::fit(Level::SCALAR, &s, &d, &mut |_| {}).expect("a fit");
    let r = fit::report(Level::detect(), &s, &warm, &d, &p, "fixture").expect("a report");
    let m = export::load(&r.file, Level::detect()).expect("loads");
    kit::check(m.as_ref(), &ROWS_2, &[]).expect("the kit");
    assert_eq!(r.integer.observations as usize, d.held.len());
    assert!(
        r.integer.share_max < 256.0,
        "only softmax_q16's table: {}",
        r.integer
    );
    assert_eq!(r.integer.argmax_same, r.integer.decisions, "{}", r.integer);
    assert!(r.top1.1 > 0 && r.top1.0 <= r.top1.1);
}

#[test]
fn the_split_shuffle_and_targets_are_fixed_by_the_records() {
    let held = (0..10_000u64).filter(|&g| fit::held_out(g, 0.1)).count();
    assert!((900..1_100).contains(&held), "{held} of 10000 held out");
    assert!((0..100).all(|g| !fit::held_out(g, 0.0) && fit::held_out(g, 1.0)));
    let side: Vec<bool> = (0..100).map(|g| fit::held_out(g, 0.3)).collect();
    assert_eq!(
        side,
        (0..100).map(|g| fit::held_out(g, 0.3)).collect::<Vec<_>>()
    );

    let mut a: Vec<usize> = (0..50).collect();
    let mut b = a.clone();
    fit::shuffle(&mut a, 7, 3);
    fit::shuffle(&mut b, 7, 3);
    assert_eq!(a, b);
    let mut sorted = a.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..50).collect::<Vec<_>>(), "a permutation");
    fit::shuffle(&mut b, 7, 4);
    assert_ne!(a, b, "another epoch, another order");

    let dir = scratch("targets");
    let (paths, _) = corpus_files(&dir);
    let c = corpus::load(&paths, None).expect("a corpus");
    let s = Settings {
        holdout: 0.5,
        ..Settings::default()
    };
    let d = Data::new(&c, &s).expect("inputs");
    for (i, r) in c.records.iter().enumerate() {
        let on = d.held.contains(&i);
        assert_eq!(on, fit::held_out(r.seed, 0.5), "by seed");
        let x = &d.inputs[i];
        // The fixture's winner is the deciding seat: relative row 0.
        assert_eq!(d.value[i][0], 1.0);
        let total: u32 = r.visits.iter().sum();
        let p: Vec<f32> = r
            .visits
            .iter()
            .map(|&v| (f64::from(v) / f64::from(total)) as f32)
            .collect();
        assert_eq!(d.policy[i], p);
        let (root, _) = fit::targets(r, x, 4, Value::Root);
        let at = |row: usize| (usize::from(r.seat) + row) % 4;
        // The fixture's even seeds list two seat rows: the target covers them.
        let sum: i64 = (0..x.seats).map(|row| r.root[at(row)]).sum();
        let want: Vec<f32> = (0..x.seats)
            .map(|row| (r.root[at(row)] as f64 / sum as f64) as f32)
            .collect();
        assert_eq!(root, want);
        let (mix, _) = fit::targets(r, x, 4, Value::Mix(0.5));
        let s: f32 = mix.iter().sum();
        assert!((s - 1.0).abs() < 1e-6 && mix[0] > 0.5, "{mix:?}");
    }
    assert_eq!(d.train.len() + d.held.len(), c.records.len());
    assert_eq!(Value::parse("mix:0.25"), Some(Value::Mix(0.25)));
    assert_eq!(Value::parse("mix:2"), None);
    assert_eq!(Value::parse("outcome"), Some(Value::Outcome));
}

/// The weights' digest of `small()` from `p0` over `d` at `lv` on `threads`.
fn warm(lv: Level, d: &Data, p0: &Params, threads: usize) -> u64 {
    let s = Settings { threads, ..small() };
    let p = fit::fit_from(lv, &s, d, p0.clone(), &mut |_| {}).expect("a warm fit");
    p.digest()
}

#[test]
fn a_checkpoint_round_trips_and_a_warm_fit_gives_one_digest() {
    let dir = scratch("warm");
    let (paths, _) = corpus_files(&dir);
    let c = corpus::load(&paths, None).expect("a corpus");
    let s = small();
    let d = Data::new(&c, &s).expect("inputs");
    let p = fit::fit(Level::SCALAR, &s, &d, &mut |_| {}).expect("a fit");
    let cfg = Config::default();

    // The checkpoint: the weights to the bit, its seats and shifts; the
    // same bytes written twice.
    let b = init::write(&p, &cfg, c.seats);
    assert_eq!(init::write(&p, &cfg, c.seats), b);
    let ck = init::read(&b).expect("reads");
    assert_eq!(ck.params, p);
    assert_eq!((ck.seats, ck.shifts), (4, (cfg.pool, cfg.ctx)));
    assert_eq!(init::load(&b, 4, Dims::V1, &cfg).expect("an init"), p);

    // The net file reads back as the trainer's dequantised weights.
    let r = fit::report(Level::SCALAR, &s, &c, &d, &p, "warm").expect("a report");
    let q = Quant::new(&p).expect("rounds");
    let from_net = init::load(&r.file, 4, Dims::V1, &cfg).expect("a net init");
    assert_eq!(from_net, q.deq, "dequantised as the trainer does");

    // A warm fit: one digest at threads 1, 3 and 8 and every level, and not
    // the cold fit's.
    for p0 in [&p, &from_net] {
        let want = warm(Level::SCALAR, &d, p0, 1);
        assert_ne!(want, p.digest());
        assert_ne!(want, FIT);
        for threads in [3, 8] {
            assert_eq!(
                warm(Level::SCALAR, &d, p0, threads),
                want,
                "threads {threads}"
            );
        }
        for lv in Level::detect().available() {
            assert_eq!(warm(lv, &d, p0, 3), want, "{}", lv.name());
        }
        println!("warm from {:#018x}: {want:#018x}", p0.digest());
    }
}

#[test]
fn an_init_of_another_arch_seats_or_shifts_is_refused_by_name() {
    let p = Params::init(5);
    let cfg = Config::default();
    let b = init::write(&p, &cfg, 4);
    // Other seats, other shifts.
    let e = init::load(&b, 2, Dims::V1, &cfg).unwrap_err();
    assert_eq!(e, InitError::Seats { file: 4, corpus: 2 });
    assert!(e.to_string().contains("4 seats for a corpus of 2"), "{e}");
    let other = Config { pool: 4, ..cfg };
    assert!(matches!(
        init::load(&b, 4, Dims::V1, &other),
        Err(InitError::Shifts { .. })
    ));
    // Another architecture: a renamed arch (re-signed trailer), and a uniform net file.
    let resign = |x: &mut [u8]| {
        let n = x.len() - 8;
        let t = gx_infer::file::fnv(&x[..n]);
        x[n..].copy_from_slice(&t.to_le_bytes());
    };
    let mut x = b.clone();
    x[12..15].copy_from_slice(b"rnn");
    resign(&mut x);
    let e = init::load(&x, 4, Dims::V1, &cfg).unwrap_err();
    assert!(
        matches!(&e, InitError::Arch { name, .. } if name == "rnn"),
        "{e}"
    );
    assert!(e.to_string().contains("another architecture: rnn/1"), "{e}");
    let u = gx_infer::Uniform::file(4, &ROWS_2);
    let e = init::load(&u, 4, Dims::V1, &cfg).unwrap_err();
    assert!(
        matches!(&e, InitError::Arch { name, .. } if name == "uniform"),
        "{e}"
    );
    // A corrupt header or body byte reports Trailer before parsing body fields.
    let mut x = b.clone();
    x[8] ^= 0xff;
    assert_eq!(init::read(&x).unwrap_err(), InitError::Trailer);
    let mut x = b.clone();
    let mid = x.len() / 2;
    x[mid] ^= 1;
    assert_eq!(init::read(&x).unwrap_err(), InitError::Trailer);
    // Truncated before trailer is Torn; truncated mid-body fails Trailer check.
    assert_eq!(init::read(&b[..12]).unwrap_err(), InitError::Torn);
    assert_eq!(
        init::read(&b[..b.len() - 3]).unwrap_err(),
        InitError::Trailer
    );
    let mut x = b.clone();
    let at = b.len() - 8 - 4 * p.data.len() - 8;
    x[at] ^= 1;
    resign(&mut x);
    assert!(matches!(init::read(&x), Err(InitError::Digest { .. })));
    assert_eq!(
        init::load(b"not an init", 4, Dims::V1, &cfg).unwrap_err(),
        InitError::Format
    );
}

#[test]
fn a_corpus_window_is_its_runs_files_in_order() {
    let dir = scratch("window");
    let h = header(ENCODER, ROWS_2.hash(), 4);
    let mut want = Vec::new();
    for (i, first) in [1u64, 20, 40].into_iter().enumerate() {
        let run = dir.join(format!("iter{i}"));
        std::fs::create_dir_all(&run).expect("a run directory");
        for (j, f) in [first, first + 5].into_iter().enumerate() {
            let p = run.join(format!("pair{j}.gxtrain"));
            std::fs::write(&p, file(&h, f, 2).0).expect("a corpus file");
            want.push(p);
        }
        std::fs::write(run.join("notes.txt"), b"not a corpus").expect("a note");
    }
    let mut got = Vec::new();
    for i in 1..3 {
        got.extend(corpus::files_in(&dir.join(format!("iter{i}"))).expect("listed"));
    }
    assert_eq!(got, want[2..]);
    let c = corpus::load(&got, None).expect("the window");
    assert_eq!(c.records.len(), 4 * 2 * 5);
    assert!(corpus::files_in(&dir).is_err(), "a directory of no corpus");
}

#[test]
fn eval_losses_uniform_baseline_and_cosine_clip_fit_are_deterministic() {
    let dir = scratch("diag");
    let (paths, _) = corpus_files(&dir);
    let c = corpus::load(&paths, None).expect("a corpus");
    let s = Settings {
        lr_decay: LrDecay::Cosine,
        grad_clip: 1.0,
        ..small()
    };
    let d = Data::new(&c, &s).expect("inputs");
    let base = fit::uniform_baseline(&s.net, &d, &d.held);
    assert!(base.value > 0.0 && base.policy > 0.0, "{base:?}");
    let want_pol = d.held.iter().map(|&i| (c.records[i].cand.iter().filter(|&&m| m).count() as f64).ln()).sum::<f64>()
        / d.held.len() as f64;
    assert!((base.policy - want_pol).abs() < 1e-6, "{base:?}");
    let s_all = Settings { cand_mask: false, ..s };
    let base_all = fit::uniform_baseline(&s_all.net, &Data::new(&c, &s_all).expect("all"), &d.held);
    assert!((base_all.policy - 8f64.ln()).abs() < 1e-6, "{base_all:?}");

    let mut e1 = Vec::new();
    let p1 = fit::fit(Level::SCALAR, &s, &d, &mut |e| e1.push(*e)).expect("fit 1");
    assert_eq!(e1.len(), 2);
    assert!(
        e1[0].lr > e1[1].lr,
        "cosine decay: {:?}",
        (e1[0].lr, e1[1].lr)
    );
    assert!(e1[1].held_top1.1 > 0);
    assert!(e1[1].sat.iter().all(|st| st.total > 0));

    let s3 = Settings { threads: 3, ..s };
    let mut e3 = Vec::new();
    let p3 = fit::fit(Level::SCALAR, &s3, &d, &mut |e| e3.push(*e)).expect("fit 3");
    assert_eq!((p3.digest(), e3), (p1.digest(), e1));
}

#[test]
fn streaming_load_matches_corpus_load_to_the_bit() {
    let dir = scratch("stream");
    let (paths, _) = corpus_files(&dir);
    let s = small();
    let c = corpus::load(&paths, None).expect("cold");
    let (meta, ds) = Data::load_stream(&paths, &s).expect("stream");
    assert_eq!(meta.seats, c.seats);
    assert_eq!(meta.one, c.one);
    assert_eq!(meta.digests, c.digests);
    assert_eq!(meta.key, c.key);
    assert_eq!(meta.records, c.records.len());
    let dc = Data::from_corpus(c, &s).expect("from_corpus");
    assert_eq!(ds.inputs, dc.inputs);
    assert_eq!(ds.value, dc.value);
    assert_eq!(ds.policy, dc.policy);
    assert_eq!(ds.policy_mask, dc.policy_mask);
    assert_eq!(ds.train, dc.train);
    assert_eq!(ds.held, dc.held);
    let p = fit::fit(Level::SCALAR, &s, &ds, &mut |_| {}).expect("fit");
    assert_eq!(p.digest(), FIT);
    let r = fit::report_data(Level::detect(), &s, &ds, &p, "stream").expect("report");
    assert_eq!(r.integer.observations as usize, ds.held.len());
}

fn write_mixed_corpus(path: &std::path::Path) {
    let (h, p) = (header(ENCODER, ROWS_2.hash(), 4), (POT / 3) as u32);
    let c = |o, v, q| Cand {
        option: o,
        visits: v,
        prior: p,
        q,
    };
    let cands = [c(0, 10, 39_321), c(1, 20, 9_830), c(2, 0, 0)];
    let (root, zero) = ([19_660, 15_000, 15_000, 15_000], [0i64; 4]);
    let (mut out, mut w) = (Vec::new(), Writer::default());
    rec::header(&h, &mut out);
    for g in 0..8u64 {
        for s in 0..4u8 {
            let mut x = observation((g * 8 + u64::from(s)) * 2);
            x.n = 4;
            x.options.truncate(ROWS_2.option_cells(4));
            let pairs = [(&cands[..], &root[..]), (&[][..], &zero[..])];
            for (k, (cs, val)) in pairs.into_iter().enumerate() {
                let d = Decision {
                    at: u64::from(s) * 2 + k as u64,
                    turn: 2 + u32::from(s) + (k as u32) * 4,
                    seat: s,
                    choice: 0,
                    rows: &x.rows,
                    cells: &x.cells,
                    options: &x.options,
                    cands: cs,
                    value: val,
                };
                w.sample(&h, &d).expect("sample");
            }
        }
        let shares = match g {
            6 => vec![POT / 2, 0, POT / 2, 0],
            7 => vec![0; 4],
            _ => (0..4)
                .map(|s| if s == (g as usize + 2) % 4 { POT } else { 0 })
                .collect(),
        };
        let end = if g == 7 { End::Stalled } else { End::Over };
        let e = Ending {
            seed: 100 + g,
            rotation: 0,
            end,
            turn: 14,
            place2: vec![4, 6, 2, 8],
            shares,
            left: vec![0; 4],
        };
        w.finish(&h, &e, &mut out).expect("finish");
    }
    std::fs::write(path, out).expect("write");
}

#[test]
fn completed_q_and_per_seat_targets_work_for_mlp() {
    let dir = scratch("targets_with");
    let (path, cache) = (dir.join("mixed.gxtrain"), dir.join("cache"));
    write_mixed_corpus(&path);
    let paths = vec![path];
    let cold = corpus::load(&paths, Some(&cache)).expect("cold");
    let warm = corpus::load(&paths, Some(&cache)).expect("warm");
    assert!(warm.cached && cold.records == warm.records);

    let (p, r0) = ((POT / 3) as u32, &cold.records[0]);
    assert_eq!(r0.opt_prior, vec![p, p, p, 0]);
    let vis = fit::policy_target(r0, POT, Policy::Visits).expect("visits");
    let cq = fit::policy_target(r0, POT, Policy::completed_q()).expect("cq");
    assert!(vis[1] > vis[0] && vis[2] == 0.0 && vis[3] == 0.0);
    assert!((cq.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    assert!(cq[0] > cq[2] && cq[2] > cq[1] && cq[1] > 0.0 && cq[3] == 0.0);
    let mut rf = r0.clone();
    rf.opt_prior = vec![30_000, 20_000, 15_536, 0];
    rf.opt_q = vec![20_000, 20_000, 0, 0];
    rf.root = vec![20_000; 4];
    let fp = fit::policy_target(&rf, POT, Policy::completed_q()).expect("flat");
    for (i, pr) in [30_000.0, 20_000.0, 15_536.0, 0.0].into_iter().enumerate() {
        assert!((fp[i] - pr / POT as f32).abs() < 1e-5);
    }
    let ok = [
        "visits",
        "completed-q",
        "completed-q:0.25",
        "completed-q:30:0.2",
        "none",
    ];
    for s in ok {
        let p = Policy::parse(s).expect(s);
        assert_eq!(Policy::parse(&p.to_string()), Some(p));
    }
    let bad = [
        "",
        "bogus",
        "completed-q:-0.1",
        "completed-q:nan",
        "completed-q:1:2:3",
    ];
    assert!(bad.into_iter().all(|s| Policy::parse(s).is_none()));

    let mlp = |policy, holdout, threads| Settings {
        holdout,
        threads,
        value: Value::Outcome,
        policy,
        ..small()
    };
    let dm = Data::new(&cold, &mlp(Policy::completed_q(), 0.0, 1)).expect("mlp");
    for s in 0..4usize {
        let (mut win, mut tie) = (vec![0.0f32; 4], vec![0.0f32; 4]);
        win[(2 + 4 - s) % 4] = 1.0;
        tie[(4 - s) % 4] = 0.5;
        tie[(2 + 4 - s) % 4] = 0.5;
        assert!(dm.value[s * 2] == win && dm.value[s * 2 + 1] == win);
        assert!(dm.policy[s * 2].len() == 4 && dm.policy[s * 2 + 1].is_empty());
        assert_eq!(dm.value[48 + s * 2], tie);
    }
    assert!((56..64).all(|i| dm.value[i].is_empty()));
    let dnm = Data::new(&cold, &mlp(Policy::None, 0.0, 1)).expect("mlp none");
    assert!(dnm.policy.iter().all(Vec::is_empty) && dnm.value == dm.value);

    let (lv, s_vo) = (Level::SCALAR, mlp(Policy::None, 0.25, 1));
    let run = |s: &Settings, d: &Data| fit::fit(lv, s, d, &mut |_| {}).expect("fit");
    let (_, d_vo) = Data::load_stream(&paths, &s_vo).expect("stream vo");
    let (p0, p1) = (Params::init(s_vo.seed), run(&s_vo, &d_vo));
    assert_eq!(
        p1.digest(),
        run(&mlp(Policy::None, 0.25, 4), &d_vo).digest()
    );
    assert!(p1.layer(Layer::Policy) == p0.layer(Layer::Policy));
    assert_ne!(p1.layer(Layer::Value), p0.layer(Layer::Value));
    let r_vo = fit::report_data(lv, &s_vo, &d_vo, &p1, "mlp-vo").expect("report vo");
    let m_vo = export::load(&r_vo.file, lv).expect("load");
    assert_eq!(r_vo.top1, (0, 0));
    kit::check(m_vo.as_ref(), &ROWS_2, &[]).expect("kit");

    let s_cq = mlp(Policy::completed_q(), 0.25, 1);
    let (_, d_cq) = Data::load_stream(&paths, &s_cq).expect("stream cq");
    assert_eq!(Data::new(&cold, &s_cq).expect("c").policy, d_cq.policy);
    let cq1 = run(&s_cq, &d_cq).digest();
    let sv = mlp(Policy::Visits, 0.25, 1);
    let pv = run(&sv, &Data::new(&cold, &sv).expect("v")).digest();
    assert!(cq1 == run(&mlp(Policy::completed_q(), 0.25, 4), &d_cq).digest() && cq1 != pv);
}

#[test]
fn non_candidate_option_row_does_not_affect_policy_loss() {
    let dir = scratch("cand_mask");
    let path = dir.join("mixed.gxtrain");
    write_mixed_corpus(&path);
    let c1 = corpus::load(&[path], None).expect("cold");
    assert_eq!(c1.records[0].cand, vec![true, true, true, false]);
    let (mut c2, w, p) = (c1.clone(), ROWS_2.options.width(), Params::init(3));
    c2.records[0].options[3 * w..4 * w].iter_mut().for_each(|v| *v = if *v == 0 { 7 } else { 0 });
    for policy in [Policy::Visits, Policy::completed_q()] {
        let s = Settings { holdout: 0.0, policy, ..Settings::default() };
        let l = |c: &Corpus| fit::eval_losses(Level::SCALAR, &s.net, &p, &Data::new(c, &s).expect("d"), &[0]).expect("e").loss.policy.to_bits();
        assert_eq!(l(&c1), l(&c2), "{policy}");
    }
}
