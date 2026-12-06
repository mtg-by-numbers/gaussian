//! The corpus: `gxtrain/1` files read cold and from the dense cache give the
//! same records, each one's observation the one recorded; a cache that is
//! corrupt is rebuilt; a torn file, another encoder or schema hash, and a
//! file of other seats are refused by name.

gx_alloc::install!();

use gx_encode::rows::{ROWS_2, SEAT2_W};
use gx_infer::kit::{Owned, fixed};
use gx_infer::mlp::ENCODER;
use gx_log::game::End;
use gx_log::train::{self as rec, Cand, Decision, Ending, Header, Refused, Shape, Writer};
use gx_train::corpus::{self, Why};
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
