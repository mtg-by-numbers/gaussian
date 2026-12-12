//! A game of two seats on the `rows/2` layout, record to export (issue #4180): a `gxtrain/1`
//! file of two seats is fit, exported and loaded, and its value head writes two shares of the
//! pot; a corpus of two seat counts is refused by name.

gx_alloc::install!();

use gx_encode::rows::{ROWS_2, SEAT2_W};
use gx_infer::kit::{Owned, fixed};
use gx_infer::mlp::ENCODER;
use gx_infer::{Out, POT, Scratch};
use gx_log::game::End;
use gx_log::train::{self as rec, Cand, Decision, Ending, Header, Shape, Writer};
use gx_simd::Level;
use gx_train::corpus::{self, Why};
use gx_train::fit::{self, Data, Settings, Value};
use std::path::PathBuf;

/// The pot of a record, as the writer's header names it.
const ONE: u64 = 65_536;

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
    let d = base.join(format!("gx-train-two-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("a scratch directory");
    d
}

fn header(seats: u8) -> Header {
    let shape = |b: &gx_encode::schema::Block| Shape {
        name: b.name.to_owned(),
        width: b.width() as u16,
        max: b.rows.max() as u16,
    };
    Header {
        commit: "test".to_owned(),
        cards: "none".to_owned(),
        label: "two-seat".to_owned(),
        record: 0,
        encoder: ENCODER.to_owned(),
        hash: ROWS_2.hash(),
        seats,
        one: ONE,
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

/// A `gxtrain/1` file of `games` games, five samples each, at `h.seats` seats.
fn file(h: &Header, games: u64) -> (Vec<u8>, Vec<Owned>) {
    let (mut out, mut w, mut xs) = (Vec::new(), Writer::default(), Vec::new());
    rec::header(h, &mut out);
    let seats = usize::from(h.seats);
    for g in 1..=games {
        let mut r = g * 1_000;
        for i in 0..5u64 {
            let x = observation(g * 31 + i);
            let cands: Vec<Cand> = (0..3)
                .map(|k| Cand {
                    option: (draw(&mut r) % 8) as u16,
                    visits: (draw(&mut r) % 40) as u32 + u32::from(k == 0),
                    prior: (ONE / 3) as u32,
                    q: (draw(&mut r) % ONE) as i64 - 1_000,
                })
                .collect();
            let value: Vec<i64> = (0..seats).map(|_| (draw(&mut r) % ONE) as i64).collect();
            let d = Decision {
                at: i * 3,
                turn: 1 + i as u32,
                seat: (g % seats as u64) as u8,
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
        let win = g as usize % seats;
        let end = Ending {
            seed: g,
            rotation: (g % seats as u64) as u8,
            end: End::Over,
            turn: 9,
            place2: (0..seats).map(|s| if s == win { 2 } else { 5 }).collect(),
            shares: (0..seats).map(|s| if s == win { ONE } else { 0 }).collect(),
            left: vec![0; seats],
        };
        w.finish(h, &end, &mut out).expect("a game");
    }
    (out, xs)
}

fn write(dir: &std::path::Path, name: &str, seats: u8, games: u64) -> (PathBuf, Vec<Owned>) {
    let (b, xs) = file(&header(seats), games);
    let p = dir.join(name);
    std::fs::write(&p, b).expect("a corpus file");
    (p, xs)
}

#[test]
fn a_two_seat_record_is_fit_exported_and_its_value_head_writes_two_shares() {
    let dir = scratch("fit");
    let (path, xs) = write(&dir, "two.gxtrain", 2, 6);
    let c = corpus::load(&[path], None).expect("a corpus");
    assert_eq!((c.seats, c.one, c.records.len()), (2, ONE, 30));

    let s = Settings {
        epochs: 1,
        float_epochs: 0,
        batch: 8,
        lr: 3e-3,
        holdout: 0.0,
        threads: 1,
        value: Value::Outcome,
        ..Settings::default()
    };
    let d = Data::new(&c, &s).expect("inputs");
    let p = fit::fit(Level::SCALAR, &s, &d, &mut |_| {}).expect("a fit");
    let r = fit::report(Level::SCALAR, &s, &c, &d, &p, "two-seat").expect("a report");

    let m = gx_train::export::load(&r.file, Level::SCALAR).expect("the file loads");
    let info = m.info();
    assert_eq!(info.heads[0].len, 2, "a value head of two seats");
    let (mut sc, mut cells) = (Scratch::new(info), vec![0; info.out_cells()]);
    for x in &xs {
        m.eval(&x.obs(), info.all(), &mut sc, &mut Out { cells: &mut cells })
            .expect("an evaluation");
        let shares = &cells[..2];
        assert_eq!(shares.iter().map(|&v| i64::from(v)).sum::<i64>(), i64::from(POT));
    }
}

#[test]
fn a_corpus_of_two_and_four_seats_is_refused_by_name() {
    let dir = scratch("mixed");
    let (two, _) = write(&dir, "two.gxtrain", 2, 1);
    let (four, _) = write(&dir, "four.gxtrain", 4, 1);
    for paths in [[two.clone(), four.clone()], [four, two]] {
        let e = corpus::load(&paths, None).expect_err("two seat counts");
        assert_eq!(e.why, Why::Mixed("seats"), "{e}");
        assert_eq!(e.path, paths[1]);
        assert!(e.to_string().contains("its seats differs"), "{e}");
    }
}
