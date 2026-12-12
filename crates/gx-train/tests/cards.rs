//! `mlp/2` in training, over a synthetic `rows/4` corpus whose winner only
//! the cards tell: one digest at any thread count and level, the exported
//! net agreeing with the trainer's integer pass, the corpus learned with
//! a card table and not without one, a card never seen left at zero, warm
//! starts, and the refusals.

gx_alloc::install!();

use gx_encode::rows::{OBJECT2_W, ROWS_2, SEAT2_W};
use gx_infer::kit;
use gx_infer::mlp::Dims;
use gx_infer::mlp::dims::card_row;
use gx_log::game::End;
use gx_simd::Level;
use gx_train::corpus::{Corpus, Record};
use gx_train::fit::{self, Data, Policy, Settings};
use gx_train::init::{self, InitError};
use gx_train::param::{Params, set_dims};
use gx_train::{cards, export};

/// Keys of the two cards, in different rows of 64.
const CARD: [i32; 2] = [101, 202];

/// `games` one-record games of two seats: the viewer holds card 0 and wins,
/// or card 1 and loses; every other cell is the same.
fn corpus(games: u64, keyed: bool) -> Corpus {
    let (sw, ow) = (usize::from(SEAT2_W), usize::from(OBJECT2_W));
    let records = (0..games).map(|g| {
        let win = g % 2;
        let mut cells = vec![5, 1, 0, 0, 2, 0, 1];
        for seat in 0..2 {
            let mut row = vec![0; sw];
            (row[0], row[2], row[8], row[9]) = (seat, 40, 3, 60);
            cells.extend(row);
        }
        let mut hand = vec![0; ow];
        (hand[0], hand[2], hand[3], hand[20]) = (6, CARD[win as usize], 1, -1);
        cells.extend(hand);
        let mut shares = vec![0u64; 2];
        shares[win as usize] = 1_000;
        Record {
            seed: g,
            rotation: 0,
            seat: 0,
            end: End::Over,
            keyed,
            rows: vec![1, 2, 1, 0],
            cells,
            n: 0,
            options: Vec::new(),
            visits: Vec::new(),
            root: vec![0; 2],
            shares,
            turn: 5,
            end_turn: 9,
            place2: vec![2, 4],
            left: vec![0; 2],
            opt_q: Vec::new(),
            opt_prior: Vec::new(),
            cand: Vec::new(),
        }
    });
    Corpus {
        seats: 2,
        one: 1_000,
        digests: vec![1],
        key: 1,
        cached: false,
        records: records.collect(),
    }
}

fn dims(emb: usize, hid: usize, rows: usize) -> Dims {
    Dims {
        emb,
        hid,
        cards: rows,
        opts: rows / 4,
    }
}

fn settings(dims: Dims, threads: usize) -> Settings {
    Settings {
        dims,
        threads,
        epochs: 16,
        float_epochs: 8,
        batch: 16,
        lr: 3e-3,
        policy: Policy::None,
        ..Settings::default()
    }
}

/// The weights and the last held-out value loss.
fn run(lv: Level, s: &Settings, d: &Data) -> (Params, f64) {
    let mut held = 0.0;
    let p = fit::fit(lv, s, d, &mut |e| held = e.held.value).expect("fits");
    (p, held)
}

#[test]
fn only_a_net_with_a_card_table_learns_what_the_cards_tell() {
    let c = corpus(160, true);
    let chance = 2f64.ln();
    for (d, learns) in [
        (Dims::V1, false),
        (dims(48, 96, 0), false),
        (dims(32, 64, 64), true),
        (dims(48, 96, 64), true),
    ] {
        let s = settings(d, 4);
        let data = Data::new(&c, &s).expect("reads");
        assert!(data.held.len() > 5, "{} held out", data.held.len());
        let (p, held) = run(Level::detect(), &s, &data);
        println!("{d:?}: held-out value loss {held:.4}, chance {chance:.4}");
        assert_eq!(held < 0.1, learns, "{d:?}: {held}");
        assert!(learns || held > 0.95 * chance, "{d:?}: {held}");
        // The exported net against the trainer's integer pass: the share
        // differs by the integer softmax's steps alone (2^-9).
        let r = fit::report_data(Level::detect(), &s, &data, &p, "t").expect("exports");
        assert!(r.integer.observations > 5, "{}", r.integer);
        assert!(r.integer.share_max < 128.0, "{d:?}: {}", r.integer);
        let m = export::load(&r.file, Level::detect()).expect("loads");
        assert!(
            kit::check(m.as_ref(), d.schema(), &[])
                .expect("the kit")
                .gold
        );
        assert_eq!(m.info().major, if d == Dims::V1 { 1 } else { 2 });
        // Only the two cards' rows ever moved.
        let rows = p.table(cards::CARDS).chunks(d.emb).enumerate();
        let moved: Vec<usize> = rows
            .filter(|(_, r)| r.iter().any(|&v| v != 0.0))
            .map(|(i, _)| i)
            .collect();
        let want = CARD.map(|k| card_row(k, d.cards));
        let mut want: Vec<usize> = want.into_iter().flatten().collect();
        want.sort_unstable();
        assert_eq!(moved, want, "{d:?}");
    }
}

#[test]
fn one_seed_gives_one_digest_at_any_thread_count_and_level() {
    let (c, d) = (corpus(80, true), dims(16, 32, 64));
    let mut first = None;
    for threads in [1, 3, 8] {
        for lv in [Level::SCALAR, Level::detect()] {
            let s = settings(d, threads);
            let data = Data::new(&c, &s).expect("reads");
            let digest = run(lv, &s, &data).0.digest();
            assert_eq!(*first.get_or_insert(digest), digest, "{threads} {lv:?}");
        }
    }
}

#[test]
fn a_checkpoint_continues_and_a_plain_net_takes_tables() {
    let (plain, keyed) = (dims(16, 32, 0), dims(16, 32, 64));
    let s = settings(keyed, 2);
    let data = Data::new(&corpus(80, true), &s).expect("reads");
    let (p, _) = run(Level::detect(), &s, &data);
    let ck = init::write(&p, &s.net, 2);
    assert_eq!(init::load(&ck, 2, keyed, &s.net).expect("its own"), p);
    // From the net file: the rounded weights, tables too.
    let r = fit::report_data(Level::detect(), &s, &data, &p, "t").expect("exports");
    let q = init::load(&r.file, 2, keyed, &s.net).expect("a net");
    assert_eq!(q, gx_train::quant::Quant::new(&p).expect("rounds").deq);
    // A net without tables starts a fit with them as the same function.
    let base = Params::init_of(plain, 5);
    let ck = init::write(&base, &s.net, 2);
    let up = init::load(&ck, 2, keyed, &s.net).expect("takes tables");
    assert_eq!(up.data[..base.data.len()], base.data[..]);
    assert!(up.data[base.data.len()..].iter().all(|&v| v == 0.0));
    // Other widths, and tables the fit has not, are refused by name.
    for (b, fit) in [
        (&ck, dims(32, 64, 64)),
        (&init::write(&p, &s.net, 2), plain),
    ] {
        let e = init::load(b, 2, fit, &s.net).expect_err("refused");
        assert!(matches!(e, InitError::Dims { .. }), "{e}");
    }
}

#[test]
fn a_corpus_without_keys_is_refused_by_a_net_with_tables() {
    let c = corpus(8, false);
    let e = Data::new(&c, &settings(dims(32, 64, 64), 1)).expect_err("refused");
    assert!(e.to_string().contains("--train-encoder rows/4"), "{e}");
    // mlp/1 reads the same inputs from either encoder.
    let s = settings(Dims::V1, 1);
    let of = |keyed| Data::new(&corpus(8, keyed), &s).expect("reads").inputs;
    assert_eq!(of(true), of(false));
    assert_eq!(ROWS_2.blocks.len(), c.records[0].rows.len());
}

#[test]
fn the_flags_set_width_and_tables_apart() {
    let mut d = Dims::V1;
    set_dims(&mut d, "--card-rows", "1024").expect("rows");
    assert_eq!(
        d,
        Dims {
            cards: 1024,
            opts: 256,
            ..Dims::V1
        }
    );
    set_dims(&mut d, "--width", "64,256").expect("widths");
    assert_eq!(d, dims(64, 256, 1024));
    set_dims(&mut d, "--card-rows", "64,0").expect("rows");
    assert_eq!((d.cards, d.opts, d.emb), (64, 0, 64));
    for (f, v) in [
        ("--width", "64"),
        ("--width", "30,64"),
        ("--card-rows", "1000"),
        ("--card-rows", "x"),
    ] {
        assert!(set_dims(&mut d.clone(), f, v).is_err(), "{f} {v}");
    }
}
