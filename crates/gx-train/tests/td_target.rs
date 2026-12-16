//! Truncated `TD(lambda, K)` value target tests: exact values, boundary cases,
//! 2-seat and 4-seat interleaving, missing/zero `root_v`, and `Data`/`AttnData` parity.

gx_alloc::install!();

use gx_encode::rows::{ROWS_2, SEAT2_W};
use gx_infer::kit::fixed;
use gx_infer::mlp::ENCODER;
use gx_log::game::End;
use gx_log::train::{self as rec, Cand, Decision, Ending, Header, Shape, Writer};
use gx_simd::Level;
use gx_train::attn::{AttnData, AttnSettings};
use gx_train::corpus::{self, Record};
use gx_train::fit::{
    self, Data, Policy, Settings, TD_HORIZON, TD_LAMBDA, Value, project_seats, td_game_targets,
    unleaf, value_target,
};
use std::path::{Path, PathBuf};

const POT: u64 = 65_536;
type GameSpec = (u64, End, Vec<u64>, Vec<(u8, Vec<i64>, usize)>);

fn mk(seed: u64, shares: &[u64], end: End, rvs: &[&[i64]]) -> Vec<Record> {
    let s = shares.len();
    let (sh, z) = (shares.to_vec(), vec![0; s]);
    rvs.iter()
        .enumerate()
        .map(|(i, rv)| Record {
            seed,
            rotation: 0,
            seat: (i % s.max(1)) as u8,
            end,
            keyed: false,
            rows: vec![1, s as u16, 0, 0],
            cells: vec![],
            n: 1,
            options: vec![],
            visits: vec![4],
            root: rv.to_vec(),
            shares: sh.clone(),
            turn: 1,
            end_turn: 4,
            place2: vec![0; s],
            left: z.clone(),
            opt_q: vec![0],
            opt_prior: vec![POT as u32],
            cand: vec![true],
        })
        .collect()
}

fn near<T: Copy + Into<f64>>(got: &[T], want: &[f64], tol: f64) {
    assert_eq!(got.len(), want.len());
    for (i, (&g, &w)) in got.iter().zip(want).enumerate() {
        assert!((g.into() - w).abs() <= tol, "[{i}]: {} != {w}", g.into());
    }
}

fn td0(g: &[Record], lam: f32, k: u32) -> Vec<f64> {
    td_game_targets(g, g[0].shares.len(), POT, 0.0, (lam, k))[0]
        .clone()
        .unwrap()
}

fn write_corpus(path: &Path, seats: u8, games: &[GameSpec]) {
    let sh = |b: &gx_encode::schema::Block| Shape {
        name: b.name.into(),
        width: b.width() as u16,
        max: b.rows.max() as u16,
    };
    let h = Header {
        commit: "t".into(),
        cards: "none".into(),
        label: "td".into(),
        record: 0,
        encoder: ENCODER.into(),
        hash: ROWS_2.hash(),
        seats,
        one: POT,
        blocks: ROWS_2.blocks.iter().map(sh).collect(),
        options: sh(&ROWS_2.options),
    };
    let (mut out, mut w, sn) = (Vec::new(), Writer::default(), usize::from(seats));
    rec::header(&h, &mut out);
    let cands = [Cand {
        option: 0,
        visits: 8,
        prior: (POT / 2) as u32,
        q: 1_000,
    }];
    for (seed, end, shares, steps) in games {
        for (i, (seat, root, live)) in steps.iter().enumerate() {
            let mut x = fixed(&ROWS_2, (i as u8).wrapping_add(*seed as u8));
            x.rows[1] = *live as u16;
            for r in 0..*live {
                x.cells[ROWS_2.offset(1) + r * usize::from(SEAT2_W)] = r as i32;
            }
            let d = Decision {
                at: i as u64,
                turn: i as u32 + 1,
                seat: *seat,
                choice: 0,
                rows: &x.rows,
                cells: &x.cells,
                options: &x.options,
                cands: &cands,
                value: root,
            };
            w.sample(&h, &d).expect("sample");
        }
        let end = Ending {
            seed: *seed,
            rotation: 0,
            end: *end,
            turn: steps.len() as u32 + 1,
            place2: vec![2; sn],
            shares: shares.clone(),
            left: vec![0; sn],
        };
        w.finish(&h, &end, &mut out).expect("game");
    }
    std::fs::write(path, out).expect("write corpus");
}

#[test]
fn cli_value_parse_and_display_cover_valid_and_invalid_td() {
    let td = |lambda, horizon| Some(Value::Td { lambda, horizon });
    for (s, want) in [
        ("td", td(TD_LAMBDA, TD_HORIZON)),
        ("td:0.7:8", td(0.7, 8)),
        ("td:0.5", td(0.5, TD_HORIZON)),
        ("td:0.0:1", td(0.0, 1)),
        ("td:1.0:16", td(1.0, 16)),
    ] {
        let got = Value::parse(s);
        assert_eq!(got, want, "{s}");
        assert_eq!(Value::parse(&got.unwrap().to_string()), want);
    }
    let bad = "td: td:0.7: td:-0.01:8 td:1.01:8 td:NaN:8 td:inf:8 \
               td:0.7:0 td:0.7:-1 td:0.7:8:1 td:abc:8 td:0.7:abc mix:NaN";
    for s in bad.split_whitespace() {
        assert_eq!(Value::parse(s), None, "must reject {s:?}");
    }
}

#[test]
fn hand_computed_td_07_8_matches_short_and_long_trajectories() {
    let g = mk(
        1,
        &[POT, 0, 0, 0],
        End::Over,
        &[
            &[250, 250, 250, 250],
            &[400, 300, 200, 100],
            &[600, 200, 100, 100],
            &[800, 100, 50, 50],
        ],
    );
    let got = td_game_targets(&g, 4, POT, 0.0, (0.7, 8));
    let want = [
        [0.7066, 0.1467, 0.08835, 0.05835],
        [0.838, 0.081, 0.0405, 0.0405],
        [0.94, 0.03, 0.015, 0.015],
        [1.0, 0.0, 0.0, 0.0],
    ];
    for (t, w) in want.iter().enumerate() {
        near(got[t].as_deref().unwrap(), w, 1e-6);
    }

    // Long 2-seat game (T = 12 > K + 1 = 9): t=0 truncates at t+9 and ignores t>=10 and z.
    let ps: Vec<f64> = (0..12).map(|i| 0.10 + 0.05 * i as f64).collect();
    let mut long = mk(2, &[POT, 0], End::Over, &[&[0, 0][..]; 12]);
    for (r, &p) in long.iter_mut().zip(&ps) {
        let a = (p * 10_000.0).round() as i64;
        r.root = vec![a, 10_000 - a];
    }
    let l = f64::from(0.7f32);
    let w0: f64 = (1..=8)
        .map(|n| (1.0 - l) * l.powi(n - 1) * ps[n as usize])
        .sum::<f64>()
        + l.powi(8) * ps[9];
    near(&td0(&long, 0.7, 8), &[w0, 1.0 - w0], 1e-7);
    long.iter_mut().for_each(|r| r.shares = vec![0, POT]);
    let flip = td_game_targets(&long, 2, POT, 0.0, (0.7, 8));
    near(flip[0].as_deref().unwrap(), &[w0, 1.0 - w0], 1e-7);
    near(flip[11].as_deref().unwrap(), &[0.0, 1.0], 1e-7);
}

#[test]
fn boundary_cases_missing_root_and_unleaf_composition() {
    let g = mk(
        10,
        &[0, POT],
        End::Over,
        &[&[800, 200], &[600, 400], &[300, 700]],
    );
    let step1 = td_game_targets(&g, 2, POT, 0.0, (0.0, 1));
    for (got, w) in step1.iter().zip([[0.6, 0.4], [0.3, 0.7], [0.0, 1.0]]) {
        near(got.as_deref().unwrap(), &w, 1e-7);
    }
    for k in [5u32, u32::MAX] {
        for v in td_game_targets(&g, 2, POT, 0.0, (1.0, k)) {
            near(v.as_deref().unwrap(), &[0.0, 1.0], 1e-7);
        }
    }
    assert_eq!(
        project_seats(&td0(&g[..1], 0.7, 8), 2, |r| r),
        value_target(&g[0], 2, Value::td(), |r| r)
    );
    let ul = td_game_targets(&g, 2, POT, 64.0, (0.0, 1));
    let u1 = unleaf(&g[1], POT, 64.0);
    let s = (u1.root[0] + u1.root[1]) as f64;
    near(
        ul[0].as_deref().unwrap(),
        &[u1.root[0] as f64 / s, u1.root[1] as f64 / s],
        1e-7,
    );

    let g11 = mk(
        11,
        &[POT, 0],
        End::Over,
        &[&[500, 500], &[0, -50], &[200, 800]],
    );
    near(&td0(&g11, 0.5, 4), &[0.6, 0.4], 1e-7);
    let g12 = mk(12, &[POT, 0], End::Over, &[&[0, 0], &[0, 0]]);
    near(&td0(&g12, 0.7, 1), &[1.0, 0.0], 1e-7);
    let g13 = mk(13, &[0, 0], End::Capped, &[&[500, 500], &[750, 250]]);
    near(&td0(&g13, 0.7, 8), &[0.75, 0.25], 1e-7);
    let g14 = mk(14, &[0, 0], End::Stalled, &[&[0, 0]]);
    assert_eq!(td_game_targets(&g14, 2, POT, 0.0, (0.7, 8)), vec![None]);
}

#[test]
fn four_seat_interleaving_attn_parity_and_two_seat_fit_determinism() {
    let base = std::env::var_os("TEST_TMPDIR")
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(Into::into))
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_exe().unwrap().parent().unwrap().into());
    let dir = base.join(format!("gx-train-td-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    let p4 = dir.join("cmdr.gxtrain");
    let g1 = vec![
        (0, vec![250, 250, 250, 250], 4),
        (2, vec![400, 300, 200, 100], 4),
        (1, vec![600, 200, 100, 100], 4),
        (3, vec![800, 100, 50, 50], 3),
    ];
    let g2 = vec![
        (3, vec![100, 100, 200, 600], 4),
        (1, vec![50, 50, 100, 800], 4),
    ];
    let specs4 = [
        (101, End::Over, vec![POT, 0, 0, 0], g1),
        (202, End::Over, vec![0, 0, 0, POT], g2),
    ];
    write_corpus(&p4, 4, &specs4);

    let s = Settings {
        holdout: 0.0,
        value: Value::td(),
        policy: Policy::Visits,
        ..Settings::default()
    };
    let paths4 = [p4.clone()];
    let zst4 = dir.join("cmdr.gxtrain.zst");
    let raw4 = std::fs::read(&p4).expect("read raw");
    std::fs::write(&zst4, rec::compress(&raw4).expect("compress")).expect("write zst");
    let c = corpus::load(&paths4, None).expect("load");
    let d_new = Data::new(&c, &s).expect("new");
    assert_eq!(d_new.value, Data::from_corpus(c.clone(), &s).unwrap().value);
    for (label, ps, thr) in [
        ("raw t1", &paths4[..], 1usize),
        ("raw t4", &paths4[..], 4usize),
        ("zst t4", std::slice::from_ref(&zst4), 4usize),
    ] {
        for (val, rlw) in [
            (Value::td(), 0.0f32),
            (Value::td(), 64.0f32),
            (Value::Outcome, 0.0f32),
            (Value::Root, 64.0f32),
        ] {
            let st = Settings {
                value: val,
                root_leaf_weight: rlw,
                threads: thr,
                ..s
            };
            let ref_d = Data::new(&c, &st).expect("ref");
            let (_, got) = Data::load_stream(ps, &st).expect("stream");
            assert_eq!(got.inputs, ref_d.inputs, "{label} {val} inputs");
            assert_eq!(got.value, ref_d.value, "{label} {val} value");
            assert_eq!(got.policy, ref_d.policy, "{label} {val} policy");
            assert_eq!(got.policy_mask, ref_d.policy_mask, "{label} {val} mask");
        }
    }

    let want: [&[f64]; 6] = [
        &[0.7066, 0.1467, 0.08835, 0.05835],
        &[0.0405, 0.0405, 0.838, 0.081],
        &[0.03, 0.015, 0.015, 0.94],
        &[0.0, 1.0, 0.0],
        &[0.94, 0.015, 0.015, 0.03],
        &[0.0, 0.0, 1.0, 0.0],
    ];
    d_new
        .value
        .iter()
        .zip(want)
        .for_each(|(g, w)| near(g, w, 1e-5));

    let as_ = AttnSettings {
        holdout: 0.0,
        value: Some(Value::td()),
        ..AttnSettings::default()
    };
    let ac = AttnData::from_corpus(&c, &as_, None).unwrap();
    let (_, ast) = AttnData::load_stream(&paths4, &as_, None).unwrap();
    for (i, w) in want.iter().enumerate() {
        near(ac.targets[i].value(), w, 1e-5);
        near(ast.targets[i].value(), w, 1e-5);
    }
    let st_s = AttnSettings { stride: 2, ..as_ };
    let astr = AttnData::from_corpus(&c, &st_s, None).unwrap();
    for (k, src) in [(0, 0), (1, 2), (2, 4)] {
        near(astr.targets[k].value(), want[src], 1e-5);
    }

    let p2 = dir.join("pauper.gxtrain");
    let g2p: Vec<GameSpec> = (1..=6u64)
        .map(|g| {
            let (sh, r1, r2) = if g % 2 == 1 {
                (vec![POT, 0], vec![650, 350], vec![800, 200])
            } else {
                (vec![0, POT], vec![350, 650], vec![200, 800])
            };
            (
                g,
                End::Over,
                sh,
                vec![(0, vec![500, 500], 2), (1, r1, 2), (0, r2, 2)],
            )
        })
        .collect();
    write_corpus(&p2, 2, &g2p);
    let s1 = Settings {
        seed: 11,
        epochs: 2,
        float_epochs: 1,
        batch: 4,
        holdout: 0.2,
        value: Value::td(),
        ..Settings::default()
    };
    let (_, d2) = Data::load_stream(&[p2], &s1).unwrap();
    let w1 = fit::fit(Level::SCALAR, &s1, &d2, &mut |_| {}).unwrap();
    let s4 = Settings { threads: 4, ..s1 };
    let w4 = fit::fit(Level::SCALAR, &s4, &d2, &mut |_| {}).unwrap();
    assert_eq!(w1.digest(), w4.digest(), "TD fit bit-exact across threads");
    let _ = std::fs::remove_dir_all(&dir);
}
