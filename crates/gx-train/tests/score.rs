//! `gx_train::score`: one line a sample, the deciding seat's own share of the
//! result, of the search's root value (`-` where no search scored it) and of
//! each net, read through the exported file. `fit::unleaf` takes a root value
//! back through the net leaf's softmax, and a fit asked for it trains the
//! value head toward that and nothing else.

gx_alloc::install!();

use gx_encode::rows::{ROWS_2, SEAT2_W};
use gx_infer::kit::fixed;
use gx_infer::mlp::ENCODER;
use gx_infer::{Out, Scratch};
use gx_log::game::End;
use gx_log::train::{self as rec, Cand, Decision, Ending, Header, Shape, Writer};
use gx_simd::Level;
use gx_train::corpus::{self, Record};
use gx_train::export;
use gx_train::fit::{Data, Policy, Settings, Value, unleaf};
use gx_train::net::Config;
use gx_train::param::Params;
use gx_train::quant::Quant;
use gx_train::score;
use std::path::PathBuf;

const POT: u64 = 65_536;

/// A two-seat file: game 1 won by seat 1 (a searched sample of seat 0, then
/// an unsearched one of seat 1), game 2 capped with nobody winning.
fn two_games() -> Vec<u8> {
    let shape = |b: &gx_encode::schema::Block| Shape {
        name: b.name.to_owned(),
        width: b.width() as u16,
        max: b.rows.max() as u16,
    };
    let h = Header {
        commit: "test".to_owned(),
        cards: "none".to_owned(),
        label: "fixture".to_owned(),
        record: 0,
        encoder: ENCODER.to_owned(),
        hash: ROWS_2.hash(),
        seats: 2,
        one: POT,
        blocks: ROWS_2.blocks.iter().map(shape).collect(),
        options: shape(&ROWS_2.options),
    };
    let (mut out, mut w) = (Vec::new(), Writer::default());
    rec::header(&h, &mut out);
    let mut x = fixed(&ROWS_2, 0);
    x.rows[1] = 2;
    let from = ROWS_2.offset(1);
    x.cells[from + 2 * usize::from(SEAT2_W)..ROWS_2.offset(2)].fill(0);
    for s in 0..2 {
        x.cells[from + s * usize::from(SEAT2_W)] = s as i32;
    }
    let cands = [Cand {
        option: 0,
        visits: 4,
        prior: POT as u32,
        q: 1_000,
    }];
    for (g, end, shares) in [(1, End::Over, [0, POT]), (2, End::Capped, [0, 0])] {
        for (seat, cands, value) in [
            (0, &cands[..], [3 * POT as i64 / 4, POT as i64 / 4]),
            (1, &[][..], [0, 0]),
        ] {
            let d = Decision {
                at: u64::from(seat),
                turn: 3,
                seat,
                choice: 0,
                rows: &x.rows,
                cells: &x.cells,
                options: &x.options,
                cands,
                value: &value,
            };
            w.sample(&h, &d).expect("sample");
        }
        let end = Ending {
            seed: g,
            rotation: 1,
            end,
            turn: 9,
            place2: vec![4, 2],
            shares: shares.to_vec(),
            left: vec![0; 2],
        };
        w.finish(&h, &end, &mut out).expect("game");
    }
    out
}

fn written(name: &str) -> PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(Into::into))
        .map_or_else(std::env::temp_dir, PathBuf::from);
    let p = base.join(format!("gx-train-{name}-{}.gxtrain", std::process::id()));
    std::fs::write(&p, two_games()).expect("a corpus file");
    p
}

#[test]
fn a_line_a_sample_with_the_seats_own_shares() {
    let p = written("score");
    let cfg = Config {
        quant: true,
        ..Config::default()
    };
    let q = Quant::new(&Params::init(5)).expect("weights");
    let net = export::export(&q, &cfg, "n", 2).expect("a net file");
    let t = score::table(
        std::slice::from_ref(&p),
        &[("a".to_owned(), net.clone()), ("b".to_owned(), net.clone())],
        Level::SCALAR,
    )
    .expect("scores");
    let rows: Vec<Vec<&str>> = t.lines().map(|l| l.split('\t').collect()).collect();
    assert_eq!(rows[0][6..], ["result", "root", "a", "b"]);
    let want = [
        ["1", "1", "0", "3", "9", "over", "0.00000", "0.75000"],
        ["1", "1", "1", "3", "9", "over", "1.00000", "-"],
        ["2", "1", "0", "3", "9", "capped", "-", "0.75000"],
        ["2", "1", "1", "3", "9", "capped", "-", "-"],
    ];
    assert_eq!(rows.len(), 5);
    for (r, w) in rows[1..].iter().zip(want) {
        assert_eq!(r[..8], w);
    }

    // The net's column is its own value for relative seat 0, options or none.
    let m = export::load(&net, Level::SCALAR).expect("loads");
    let c = corpus::load(std::slice::from_ref(&p), None).expect("records");
    let (mut sc, mut cells) = (Scratch::new(m.info()), vec![0; m.info().out_cells()]);
    for (r, line) in c.records.iter().zip(&rows[1..]) {
        m.eval(&r.obs().obs(), m.info().all(), &mut sc, &mut Out { cells: &mut cells })
            .expect("eval");
        let own = format!("{:.5}", f64::from(cells[0]) / POT as f64);
        assert_eq!((line[8], line[9]), (own.as_str(), own.as_str()));
    }
    let _ = std::fs::remove_file(p);
}

#[test]
fn a_bad_call_is_refused() {
    let run = |a: &[&str]| {
        let a: Vec<String> = a.iter().map(|s| (*s).to_owned()).collect();
        score::run(&a, Level::SCALAR).expect_err("refused")
    };
    assert!(run(&[]).contains("usage"));
    assert!(run(&["--out", "x.tsv"]).contains("usage"));
    assert!(run(&["--nets", "x"]).contains("unknown flag"));
    assert!(run(&["--net", "/nowhere.gxn"]).contains("/nowhere.gxn"));
}

/// The net leaf at weight `w`: shares in proportion to `2^(w p / 16)`.
fn leaf(p: &[f64], w: f64) -> Vec<i64> {
    let e: Vec<f64> = p.iter().map(|x| (w * x / 16.0).exp2()).collect();
    let sum: f64 = e.iter().sum();
    e.iter().map(|x| (POT as f64 * x / sum) as i64).collect()
}

#[test]
fn unleaf_inverts_the_net_leaf_and_moves_only_the_value_target() {
    let p = written("unleaf");
    let c = corpus::load(std::slice::from_ref(&p), None).expect("records");
    let base = &c.records[0];
    for net in [vec![0.6, 0.4], vec![0.95, 0.05], vec![0.1, 0.2, 0.3, 0.4]] {
        for w in [32.0, 64.0] {
            let r = Record {
                root: leaf(&net, w),
                ..base.clone()
            };
            let back = unleaf(&r, POT, w as f32);
            for (got, want) in back.root.iter().zip(&net) {
                assert!((*got as f64 / POT as f64 - want).abs() < 1e-3, "{got} {want}");
            }
        }
    }
    // A certain win stays in range; a sample no search scored stays empty.
    let sure = Record {
        root: vec![POT as i64 - 1, 1],
        ..base.clone()
    };
    assert_eq!(unleaf(&sure, POT, 64.0).root, [POT as i64, 0]);
    assert_eq!(unleaf(&c.records[1], POT, 64.0).root, [0, 0]);

    let of = |w, policy| {
        let s = Settings {
            holdout: 0.0,
            value: Value::Root,
            root_leaf_weight: w,
            policy,
            ..Settings::default()
        };
        Data::new(&c, &s).expect("data")
    };
    let (off, on) = (of(0.0, Policy::completed_q()), of(64.0, Policy::completed_q()));
    assert_eq!(off.value[0], [0.75, 0.25]);
    // 1/2 + log2(3) / 8.
    assert!((on.value[0][0] - 0.698_12).abs() < 1e-3, "{:?}", on.value[0]);
    assert!(on.value[1].is_empty(), "no root value, no target");
    assert_eq!(off.policy, on.policy);
    let _ = std::fs::remove_file(p);
}
