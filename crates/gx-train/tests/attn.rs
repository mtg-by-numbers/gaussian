//! End-to-end tests for `attn/1` (`Perceiver / ISAB`) training: a synthetic
//! corpus trained, exported to `.gxn`, loaded by `gx_infer::load` and checked by
//! `gx_infer::kit::check`; thread-count determinism; `f32`-vs-`i8` agreement;
//! and the observation arena's codec. The gradient checks are in `tests/attn_grad.rs`.

gx_alloc::install!();

use gx_encode::Registry;
use gx_encode::rows::ROWS_2;
use gx_infer::attn::Cfg;
use gx_infer::file::Archs;
use gx_infer::kit::{check, fixed};
use gx_simd::Level;
use gx_train::attn::data::{decode_i32s, encode_i32s};
use gx_train::attn::fit::{AttnData, AttnSettings, evaluate_parallel, fit, report};
use gx_train::attn::input::{InputScratch, InputV3};
use gx_train::attn::{AttnTrainCfg, quant};
use gx_train::corpus::{Corpus, Record};
use gx_train::fit::{Policy, Value};

fn synthetic_corpus(games: u64) -> Corpus {
    let one = 10_000u64;
    let seats = 4u8;
    let mut records = Vec::new();
    for g in 0..games {
        let winner = (g % 4) as usize;
        let mut shares = vec![0u64; 4];
        shares[winner] = one;
        let mut place2 = vec![4u8, 6, 8, 2];
        place2.rotate_right(winner);
        let left = vec![if winner == 0 { 0 } else { 10 }, 12, 14, 0];

        for turn in [1u32, 3, 5, 8, 12, 16] {
            let owned = fixed(&ROWS_2, ((g + u64::from(turn)) % 2) as u8);
            let mut packed_cells = Vec::new();
            for (bi, (b, &r)) in ROWS_2.blocks.iter().zip(&owned.rows).enumerate() {
                let off = ROWS_2.offset(bi);
                let len = b.width() * usize::from(r);
                packed_cells.extend_from_slice(&owned.cells[off..off + len]);
            }
            let n_opts = usize::from(owned.n);
            let mut visits = vec![1u32; n_opts];
            let mut opt_q = vec![2_500i64; n_opts];
            if n_opts > 0 {
                let best = ((g as usize) + (turn as usize)) % n_opts;
                visits[best] = 16;
                opt_q[best] = 7_500;
            }
            let mut root = vec![1_500i64; 4];
            root[winner] = 5_500;

            records.push(Record {
                keyed: false,
                seed: 100 + g,
                rotation: 0,
                seat: (turn % 4) as u8,
                end: gx_log::game::End::Over,
                rows: owned.rows.clone(),
                cells: packed_cells,
                n: owned.n,
                options: owned.options.clone(),
                visits,
                root,
                shares: shares.clone(),
                turn,
                end_turn: 18,
                place2: place2.clone(),
                left: left.clone(),
                opt_q,
                opt_prior: vec![(one / n_opts.max(1) as u64) as u32; n_opts],
                cand: vec![true; n_opts],
            });
        }
    }
    Corpus {
        seats,
        one,
        digests: vec![1],
        key: 1,
        cached: false,
        records,
    }
}

#[test]
fn end_to_end_train_export_kit_check_and_determinism_shard_b() {
    let lv = Level::SCALAR;
    let train_c = synthetic_corpus(6);
    let eval_c = synthetic_corpus(2);
    let mut s = AttnSettings {
        seed: 7,
        epochs: 3,
        batch: 8,
        lr: 5e-3,
        threads: 1,
        agree: 16,
        cfg: AttnTrainCfg {
            model: Cfg::DEFAULT,
            ..AttnTrainCfg::default()
        },
        ..AttnSettings::default()
    };

    let data = AttnData::from_split(&train_c, &eval_c, &s, None).expect("AttnData");
    assert!(
        data.targets.iter().any(|t| !t.lead4().is_empty()),
        "multi-turn games must produce +4T lead4 targets"
    );
    assert!(
        data.targets.iter().any(|t| !t.place2().is_empty()),
        "must produce place2 targets"
    );
    assert!(
        data.targets.iter().any(|t| !t.surv().is_empty()),
        "must produce surv targets"
    );

    // Verify on-the-fly ObsArena encoding is bit-identical to InputV3::new.
    let mut sc = InputScratch::default();
    for (idx, r) in train_c.records.iter().enumerate() {
        data.encode_sample(idx, &mut sc).expect("encode_sample");
        let direct = InputV3::new(&r.obs().obs(), 4, None).expect("InputV3::new");
        assert_eq!(sc.input, direct, "on-the-fly InputV3 mismatch at {idx}");
    }

    let mut epochs_t1 = Vec::new();
    let p1 = fit(lv, &s, &data, |e| epochs_t1.push(*e)).expect("fit t=1");
    assert!(
        epochs_t1.iter().any(|e| e.best),
        "best_epoch=true with held-out data must mark at least one best epoch"
    );
    s.threads = 4;
    let mut epochs_t4 = Vec::new();
    let p4 = fit(lv, &s, &data, |e| epochs_t4.push(*e)).expect("fit t=4");
    assert_eq!(
        p1.digest(),
        p4.digest(),
        "attn/1 fit must be bit-identical across thread counts"
    );
    assert_eq!(
        epochs_t1, epochs_t4,
        "parallel eval metrics and best-epoch flags must be bit-identical across thread counts"
    );

    // Verify evaluate_parallel determinism directly.
    let ev1 = evaluate_parallel(lv, &p1, &data, &data.held, 1).expect("eval t=1");
    let ev4 = evaluate_parallel(lv, &p1, &data, &data.held, 4).expect("eval t=4");
    assert_eq!(ev1, ev4, "evaluate_parallel must be bit-identical 1 vs 4");

    // Verify stride=2 halves training samples per game while keeping full held-out set and exact lead4.
    let s_stride = AttnSettings {
        stride: 2,
        best_epoch: false,
        ..s
    };
    let data_s2 = AttnData::from_split(&train_c, &eval_c, &s_stride, None).expect("stride=2");
    assert_eq!(data_s2.train.len(), data.train.len() / 2);
    assert_eq!(data_s2.held.len(), data.held.len());
    assert!(
        data_s2.targets.iter().any(|t| !t.lead4().is_empty()),
        "strided dataset must preserve exact +4T lead4 targets"
    );
    // Check that kept sample 0 of game 0 has identical lead4 to stride=1.
    assert_eq!(data_s2.targets[0].lead4(), data.targets[0].lead4());
    let mut no_best_eps = Vec::new();
    let _ = fit(lv, &s_stride, &data_s2, |e| no_best_eps.push(*e)).expect("fit no_best");
    assert!(
        no_best_eps.iter().all(|e| !e.best),
        "best_epoch=false must not mark epochs as best"
    );

    let rep = report(lv, &data, &p1, "attn-test").expect("report");
    let loaded = gx_infer::load(&rep.file, &Registry::builtin(), &Archs::for_level(lv))
        .expect("gx_infer::load");
    check(loaded.as_ref(), &ROWS_2, &[]).expect("kit::check must pass on exported attn/1 .gxn");

    // Verify f32 vs i8 quantization agreement is tight
    assert!(rep.agree.observations > 0);
    assert!(
        rep.agree.share_mean < 500.0,
        "f32 vs i8 share_mean too large: {}",
        rep.agree
    );
    // Also verify quant::load helper works
    let _ = quant::load(&rep.file, lv).expect("quant::load");
}

#[test]
fn obs_arena_i32_codec_roundtrip() {
    let mut src = Vec::new();
    src.extend(core::iter::repeat_n(0, 150)); // multi-chunk zero run (> 64)
    src.extend(-40..=40); // inline small ints + boundaries
    src.extend([
        0,
        32,
        255,
        256,
        16_383,
        16_384,
        -33,
        -1000,
        i32::MIN,
        i32::MAX,
    ]);
    src.push(0);

    let mut encoded = Vec::new();
    encode_i32s(&src, &mut encoded);
    assert!(
        encoded.len() < src.len() * 2,
        "codec should compress sparse rows/2 data (got {} bytes for {} i32s)",
        encoded.len(),
        src.len()
    );
    let mut decoded = Vec::new();
    decode_i32s(&encoded, &mut decoded).expect("decode_i32s");
    assert_eq!(decoded, src);
}

fn scratch_dir(name: &str) -> std::path::PathBuf {
    let base = std::env::var_os("TEST_TMPDIR")
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(Into::into))
        .map_or_else(std::env::temp_dir, std::path::PathBuf::from);
    let d = base.join(format!("gx-train-attn-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn write_gxtrain_fixture(place2s: &[[u8; 4]], minor: u16, trailing: bool) -> Vec<u8> {
    use gx_encode::rows::SEAT2_W;
    use gx_log::game::{End, fnv64};
    use gx_log::train::{self as rec, Cand, Decision, Ending, Header, Shape, Writer};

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
        encoder: gx_infer::mlp::ENCODER.to_owned(),
        hash: ROWS_2.hash(),
        seats: 4,
        one: 65_536,
        blocks: ROWS_2.blocks.iter().map(shape).collect(),
        options: shape(&ROWS_2.options),
    };
    let mut out = Vec::new();
    rec::header(&h, &mut out);
    if minor > 0 {
        out[9..11].copy_from_slice(&minor.to_le_bytes());
    }
    let mut w = Writer::default();
    for (g, &p2) in place2s.iter().enumerate() {
        let win = g % 4;
        for step in 0..4u64 {
            let mut x = fixed(&ROWS_2, ((g as u64 + step) % 2) as u8);
            x.rows[1] = 4;
            for s in 0..4usize {
                x.cells[ROWS_2.offset(1) + s * usize::from(SEAT2_W)] = s as i32;
            }
            let n = usize::from(x.n).max(2);
            x.n = n as u16;
            x.options.resize(ROWS_2.option_cells(n), 0);
            let is_leaf = step % 2 == 1;
            let cands = if is_leaf {
                Vec::new()
            } else {
                vec![
                    Cand {
                        option: 0,
                        visits: 12,
                        prior: 32_768,
                        q: 40_000,
                    },
                    Cand {
                        option: 1,
                        visits: 4,
                        prior: 32_768,
                        q: 25_000,
                    },
                ]
            };
            let value = if is_leaf {
                vec![0i64; 4]
            } else {
                let mut v = vec![10_000i64; 4];
                v[win] = 35_536;
                v
            };
            let d = Decision {
                at: step * 5,
                turn: (step + 1) as u32,
                seat: (step % 4) as u8,
                choice: 0,
                rows: &x.rows,
                cells: &x.cells,
                options: &x.options,
                cands: &cands,
                value: &value,
            };
            w.sample(&h, &d).expect("sample fits");
        }
        let end = Ending {
            seed: 10 + g as u64,
            rotation: (g % 4) as u8,
            end: End::Over,
            turn: 12,
            place2: p2.to_vec(),
            shares: (0..4)
                .map(|s| if s == win { 65_536 } else { 0 })
                .collect(),
            left: (0..4)
                .map(|s| if s == win { 0 } else { 8 + s as u32 })
                .collect(),
        };
        let start = out.len();
        w.finish(&h, &end, &mut out).expect("game finishes");
        if trailing {
            let (mut g_len, mut pos, mut shift) = (0usize, start, 0u32);
            loop {
                let b = out[pos];
                pos += 1;
                g_len |= usize::from(b & 0x7f) << shift;
                if b < 0x80 {
                    break;
                }
                shift += 7;
            }
            let mut body = out[pos..pos + g_len].to_vec();
            body.extend_from_slice(&[0xba, 0xbe]);
            out.truncate(start);
            let mut rem = body.len();
            while rem >= 0x80 {
                out.push((rem as u8) | 0x80);
                rem >>= 7;
            }
            out.push(rem as u8);
            out.extend_from_slice(&body);
            out.extend_from_slice(&fnv64(&body).to_le_bytes());
        }
    }
    out
}

#[test]
fn gxtrain_place2_aux_head_outcome_value_and_compat_files_shard_c() {
    let dir = scratch_dir("place2");
    let place2s = [
        [2, 4, 6, 8],
        [8, 2, 5, 5],
        [6, 8, 2, 4],
        [5, 5, 8, 2],
        [2, 6, 4, 8],
        [4, 2, 8, 6],
    ];
    let p_cur = dir.join("cur.gxtrain");
    std::fs::write(&p_cur, write_gxtrain_fixture(&place2s, 0, false)).expect("write cur");

    // 1. Streamed gxtrain/1: place2 populates aux_place2 (rotated to relative seat rows)
    //    while value stays strictly the outcome share vector (for both root and leaf samples).
    let base_s = AttnSettings {
        seed: 11,
        epochs: 2,
        batch: 8,
        lr: 5e-3,
        holdout: 0.25,
        threads: 1,
        agree: 8,
        cfg: AttnTrainCfg {
            model: Cfg::DEFAULT,
            val_mix: 0.0,
            val_smooth: 0.0,
            aux: true,
            aux_place2_w: 0.5,
            aux_surv_w: 0.0,
            aux_lead4_w: 0.0,
            aux_opt_q_w: 0.0,
            ..AttnTrainCfg::default()
        },
        ..AttnSettings::default()
    };
    let (_, data) = AttnData::load_stream(core::slice::from_ref(&p_cur), &base_s, None)
        .expect("load_stream cur");
    assert_eq!(data.targets.len(), place2s.len() * 4);
    for (g, &p2) in place2s.iter().enumerate() {
        let win = g % 4;
        for step in 0..4usize {
            let t = &data.targets[g * 4 + step];
            let seat = step % 4;
            let raw: [f64; 4] = core::array::from_fn(|row| {
                let abs = (seat + row) % 4;
                (8.0 - f64::from(p2[abs])).max(0.0)
            });
            let sum: f64 = raw.iter().sum();
            let want_p2: Vec<f32> = raw.iter().map(|&v| (v / sum) as f32).collect();
            assert_eq!(t.place2(), want_p2.as_slice(), "g={g} step={step}");
            let want_val: Vec<f32> = (0..4)
                .map(|row| if (seat + row) % 4 == win { 1.0 } else { 0.0 })
                .collect();
            assert_eq!(t.value(), want_val.as_slice(), "value stays outcome vector");
            assert_eq!(t.outcome(), want_val.as_slice());
        }
    }

    // 2. aux_place2 actively trains the shared trunk and is dropped on gxnet/2 export.
    let p_with = fit(Level::SCALAR, &base_s, &data, |_| {}).expect("fit with aux_place2");
    let mut no_p2 = base_s;
    no_p2.cfg.aux_place2_w = 0.0;
    let p_without = fit(Level::SCALAR, &no_p2, &data, |_| {}).expect("fit without aux_place2");
    assert_ne!(
        p_with.digest(),
        p_without.digest(),
        "aux_place2_w > 0 must train shared trunk weights"
    );
    let rep = report(Level::SCALAR, &data, &p_with, "place2-aux").expect("export");
    let loaded = gx_infer::load(&rep.file, &Registry::builtin(), &Archs::for_level(Level::SCALAR))
        .expect("load exported net");
    assert_eq!(
        loaded.info().heads.len(),
        2,
        "aux_place2 is training-only and dropped on export"
    );
    check(loaded.as_ref(), &ROWS_2, &[]).expect("kit::check");
    assert_eq!(loaded.info().front, 5, "trained without card facts");
    let with = quant::export(&p_with, "facts", 4, true).expect("export");
    let with = quant::load(&with, Level::SCALAR).expect("loads");
    assert_eq!(with.info().front, 3, "trained on card facts");

    // 3. Files without placement (zeroed place2) load cleanly and skip aux_place2.
    let zeros = [[0u8; 4]; 6];
    let p_zero = dir.join("zero-place2.gxtrain");
    std::fs::write(&p_zero, write_gxtrain_fixture(&zeros, 0, false)).expect("write zero");
    let (_, d_zero) = AttnData::load_stream(core::slice::from_ref(&p_zero), &base_s, None)
        .expect("load_stream zero place2");
    assert!(d_zero.targets.iter().all(|t| t.place2().is_empty()));
    assert!(d_zero.targets.iter().all(|t| t.value().len() == 4));
    let p_z = fit(Level::SCALAR, &base_s, &d_zero, |_| {}).expect("fit without placement");
    let rep_z = report(Level::SCALAR, &d_zero, &p_z, "no-place2").expect("export zero");
    let loaded_z = gx_infer::load(&rep_z.file, &Registry::builtin(), &Archs::for_level(Level::SCALAR))
        .expect("load zero net");
    check(loaded_z.as_ref(), &ROWS_2, &[]).expect("kit::check zero");

    // 4. A later minor version with trailing bytes loads identically to 1.0.
    let p_m1 = dir.join("later-minor.gxtrain");
    let later = gx_log::train::MINOR + 1;
    std::fs::write(&p_m1, write_gxtrain_fixture(&place2s, later, true)).expect("write later minor");
    let (_, d_m1) = AttnData::load_stream(core::slice::from_ref(&p_m1), &base_s, None)
        .expect("load_stream later minor");
    assert_eq!(d_m1.targets.len(), data.targets.len());
    for (a, b) in d_m1.targets.iter().zip(&data.targets) {
        assert_eq!(a.place2(), b.place2());
        assert_eq!(a.value(), b.value());
    }
    let p_m1_fit = fit(Level::SCALAR, &base_s, &d_m1, |_| {}).expect("fit later minor");
    assert_eq!(p_m1_fit.digest(), p_with.digest());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn attn_per_seat_outcome_stalled_leaf_and_completed_q_fits_shard_c() {
    let lv = Level::SCALAR;
    let (mut tr, ev) = (synthetic_corpus(6), synthetic_corpus(2));
    for (i, r) in tr.records.iter_mut().enumerate() {
        if i % 2 == 1 {
            r.visits.fill(0);
            r.opt_prior.fill(0);
            r.root.fill(0);
        }
        if r.seed == 105 {
            r.shares.fill(0);
        }
    }
    let mk = |policy, threads| AttnSettings {
        seed: 7,
        epochs: 2,
        batch: 8,
        lr: 2e-3,
        threads,
        value: Some(Value::Outcome),
        policy,
        cfg: AttnTrainCfg {
            model: Cfg::DEFAULT,
            aux: false,
            ..AttnTrainCfg::default()
        },
        ..AttnSettings::default()
    };
    let d_vo = AttnData::from_split(&tr, &ev, &mk(Policy::None, 1), None).expect("d_vo");
    assert!(d_vo.targets.iter().all(|t| d_vo.policy_slice(t).is_empty()));
    assert!((30..36).all(|i| d_vo.targets[i].value().is_empty()));
    let mut eps = Vec::new();
    let p_vo = fit(lv, &mk(Policy::None, 1), &d_vo, |e| eps.push(*e)).expect("vo1");
    assert_eq!(
        p_vo.digest(),
        fit(lv, &mk(Policy::None, 4), &d_vo, |_| {})
            .expect("v4")
            .digest()
    );
    assert!(
        eps.iter()
            .all(|e| e.eval.pol_samples == 0 && e.train_pol == 0.0)
    );
    let rep = report(lv, &d_vo, &p_vo, "attn-vo").expect("rep");
    let m = gx_infer::load(&rep.file, &Registry::builtin(), &Archs::for_level(lv)).expect("load");
    check(m.as_ref(), &ROWS_2, &[]).expect("kit");

    let d_cq = AttnData::from_split(&tr, &ev, &mk(Policy::completed_q(), 1), None).expect("d_cq");
    assert!(d_cq.policy_slice(&d_cq.targets[1]).is_empty());
    let p0 = d_cq.policy_slice(&d_cq.targets[0]);
    let s0: f32 = p0.iter().sum();
    assert!((s0 - 1.0).abs() < 1e-5, "len={} sum={s0}", p0.len());
    let mut ecq = Vec::new();
    let p_cq = fit(lv, &mk(Policy::completed_q(), 1), &d_cq, |e| ecq.push(*e)).expect("cq1");
    let cq4 = fit(lv, &mk(Policy::completed_q(), 4), &d_cq, |_| {})
        .expect("cq4")
        .digest();
    assert!(p_cq.digest() == cq4 && ecq.iter().all(|e| e.train_pol > 0.0));
    assert_ne!(p_cq.digest(), p_vo.digest());
}

#[test]
fn all_view_zero_option_samples_rotate_outcomes_and_train_both_archs_shard_c() {
    use gx_train::fit::{self, Data, Settings};
    let (mut c, gw, sw) = (synthetic_corpus(4), ROWS_2.blocks[0].width(), usize::from(gx_encode::rows::SEAT2_W));
    for mut r in core::mem::take(&mut c.records).into_iter().filter(|r| r.rows[1] == 4) {
        (0..4).for_each(|s| r.cells[gw + s * sw] = s as i32);
        for v in 0..4u8 {
            let mut copy = r.clone();
            copy.seat = v;
            if v != 0 {
                (copy.n, copy.options, copy.visits, copy.opt_q, copy.opt_prior) = (0, vec![], vec![], vec![], vec![]);
                copy.root = vec![0; 4];
            }
            c.records.push(copy);
        }
    }
    assert_eq!(gx_train::corpus::decode(&gx_train::corpus::encode(&c), c.key, &c.digests).expect("cache").records, c.records);
    let s_mlp = Settings { seed: 3, epochs: 2, float_epochs: 1, batch: 8, holdout: 0.25, value: Value::Mix(0.5), agree: 8, ..Settings::default() };
    let dm = Data::new(&c, &s_mlp).expect("mlp data");
    for (i, r) in c.records.iter().enumerate() {
        let row = (r.shares.iter().position(|&s| s > 0).unwrap() + 4 - usize::from(r.seat)) % 4;
        if r.seat != 0 { assert!(dm.policy[i].is_empty() && (dm.value[i][row] - 1.0).abs() < 1e-6); } else { assert!(!dm.policy[i].is_empty()); }
    }
    let lv = Level::SCALAR;
    let p_mlp = fit::fit(lv, &s_mlp, &dm, &mut |_| {}).expect("mlp fit");
    let r_mlp = fit::report_data(lv, &s_mlp, &dm, &p_mlp, "mlp-av").expect("mlp report");
    check(gx_train::export::load(&r_mlp.file, lv).expect("load").as_ref(), &ROWS_2, &[]).expect("mlp kit");
    let s_attn = AttnSettings {
        seed: 3, epochs: 2, batch: 8, holdout: 0.25, agree: 8, value: Some(Value::Mix(0.5)),
        cfg: AttnTrainCfg { model: Cfg::DEFAULT, ..AttnTrainCfg::default() }, ..AttnSettings::default()
    };
    let da = AttnData::from_corpus(&c, &s_attn, None).expect("attn data");
    let p_attn = fit(lv, &s_attn, &da, |_| {}).expect("attn fit");
    let r_attn = report(lv, &da, &p_attn, "attn-av").expect("attn report");
    check(gx_infer::load(&r_attn.file, &Registry::builtin(), &Archs::for_level(lv)).expect("load").as_ref(), &ROWS_2, &[]).expect("attn kit");
}

#[test]
fn capped_no_winner_trains_both_archs_and_reports_share_shard_b() {
    use gx_log::game::End;
    use gx_log::train::{self as rec, Cand, Decision, Ending, Header, Shape, Writer};
    use gx_train::corpus;
    use gx_train::fit::{self, Data, Settings, outcome_target, value_target};

    let dir = scratch_dir("no-winner");
    let path = dir.join("nw.gxtrain");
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
        encoder: gx_infer::mlp::ENCODER.to_owned(),
        hash: ROWS_2.hash(),
        seats: 4,
        one: 65_536,
        blocks: ROWS_2.blocks.iter().map(shape).collect(),
        options: shape(&ROWS_2.options),
    };
    let (mut out, mut w) = (Vec::new(), Writer::default());
    rec::header(&h, &mut out);
    let mut x = fixed(&ROWS_2, 0);
    x.rows[1] = 4;
    for s in 0..4usize {
        x.cells[ROWS_2.offset(1) + s * usize::from(gx_encode::rows::SEAT2_W)] = s as i32;
    }
    let cands = [Cand { option: 0, visits: 8, prior: 32_768, q: 40_000 }];
    let root_v = [35_536i64, 10_000, 10_000, 10_000];
    // 6 games (2 samples each = 12): 2 Over, 2 Capped no-winner, 1 legacy Capped draw, 1 Stalled.
    let games = [
        (1u64, End::Over, vec![65_536, 0, 0, 0]),
        (2, End::Over, vec![0, 65_536, 0, 0]),
        (3, End::Capped, vec![0; 4]),
        (4, End::Capped, vec![0; 4]),
        (5, End::Capped, vec![16_384; 4]),
        (6, End::Stalled, vec![0; 4]),
    ];
    for (seed, end, shares) in games {
        for (at, cs, val) in [(0u64, &cands[..], &root_v[..]), (2, &[][..], &[0i64; 4][..])] {
            let d = Decision {
                at, turn: 1 + at as u32, seat: 0, choice: 0, rows: &x.rows,
                cells: &x.cells, options: &x.options, cands: cs, value: val,
            };
            w.sample(&h, &d).expect("sample");
        }
        let e = Ending {
            seed, rotation: 0, end, turn: 10,
            place2: if end == End::Stalled { vec![0; 4] } else { vec![5; 4] },
            shares, left: vec![0; 4],
        };
        w.finish(&h, &e, &mut out).expect("finish");
    }
    std::fs::write(&path, out).expect("write");

    let c = corpus::load(core::slice::from_ref(&path), Some(&dir.join("cache"))).expect("cold");
    let cw = corpus::load(core::slice::from_ref(&path), Some(&dir.join("cache"))).expect("warm");
    assert!(cw.cached && cw.records == c.records, "cache round-trips Record::end");
    // Indices 4..8 are the two Capped no-winner games; 8..10 legacy Capped draw; 10..12 Stalled.
    assert!(c.records[4].is_no_winner() && !c.records[8].is_no_winner() && !c.records[10].is_no_winner());
    assert_eq!(outcome_target(&c.records[4], 4, |r| r), Some(vec![0.0; 4]));
    assert_eq!(outcome_target(&c.records[8], 4, |r| r), Some(vec![0.25; 4]));
    assert_eq!(outcome_target(&c.records[10], 4, |r| r), None);
    let mix_root = value_target(&c.records[4], 4, Value::Mix(0.5), |r| r).expect("mix root");
    assert!((mix_root.iter().sum::<f32>() - 0.5).abs() < 1e-6, "{mix_root:?}");
    assert_eq!(value_target(&c.records[5], 4, Value::Mix(0.5), |r| r), Some(vec![0.0; 4]));

    // Build a control corpus where those two Capped no-winner games are Stalled (skipped).
    let mut c_skip = c.clone();
    for r in &mut c_skip.records[4..8] { r.end = End::Stalled; }

    let lv = Level::SCALAR;
    let s_mlp = Settings {
        seed: 5, epochs: 2, float_epochs: 1, batch: 6, holdout: 0.25,
        value: Value::Outcome, policy: Policy::None, agree: 8, ..Settings::default()
    };
    let dm = Data::new(&c, &s_mlp).expect("mlp data");
    assert_eq!(dm.no_winner, 4);
    assert!((dm.no_winner_share() - 4.0 / 12.0).abs() < 1e-12);
    let p_mlp = fit::fit(lv, &s_mlp, &dm, &mut |_| {}).expect("mlp fit");
    let p_mlp4 = fit::fit(lv, &Settings { threads: 4, ..s_mlp }, &dm, &mut |_| {}).expect("mlp4");
    assert_eq!(p_mlp.digest(), p_mlp4.digest());
    let p_skip = fit::fit(lv, &s_mlp, &Data::new(&c_skip, &s_mlp).expect("skip"), &mut |_| {}).expect("skip");
    assert_ne!(p_mlp.digest(), p_skip.digest(), "no-winner capped games must contribute gradient in mlp");
    let r_mlp = fit::report_data(lv, &s_mlp, &dm, &p_mlp, "mlp-nw").expect("mlp report");
    check(gx_train::export::load(&r_mlp.file, lv).expect("load").as_ref(), &ROWS_2, &[]).expect("mlp kit");

    let s_attn = AttnSettings {
        seed: 5, epochs: 2, batch: 6, holdout: 0.25, agree: 8,
        value: Some(Value::Outcome), policy: Policy::None,
        cfg: AttnTrainCfg { model: Cfg::DEFAULT, aux: false, val_smooth: 0.0, ..AttnTrainCfg::default() },
        ..AttnSettings::default()
    };
    let da = AttnData::from_corpus(&c, &s_attn, None).expect("attn data");
    assert_eq!(da.no_winner, 4);
    assert!((da.no_winner_share() - 4.0 / 12.0).abs() < 1e-12);
    let p_attn = fit(lv, &s_attn, &da, |_| {}).expect("attn fit");
    let p_attn4 = fit(lv, &AttnSettings { threads: 4, ..s_attn }, &da, |_| {}).expect("attn4");
    assert_eq!(p_attn.digest(), p_attn4.digest());
    let da_skip = AttnData::from_corpus(&c_skip, &s_attn, None).expect("attn skip");
    let p_askip = fit(lv, &s_attn, &da_skip, |_| {}).expect("attn skip fit");
    assert_ne!(p_attn.digest(), p_askip.digest(), "no-winner capped games must contribute gradient in attn");
    let r_attn = report(lv, &da, &p_attn, "attn-nw").expect("attn report");
    check(gx_infer::load(&r_attn.file, &Registry::builtin(), &Archs::for_level(lv)).expect("load").as_ref(), &ROWS_2, &[]).expect("attn kit");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `attn/1` takes the policy softmax over the root candidates: a record with
/// every row marked (or none) fits as unmasked does, bit for bit; a partial
/// mark changes the fit and the data carries it, for visits and completed-Q.
#[test]
fn candidate_mask_matches_unmasked_when_all_or_none_marked_shard_a() {
    let lv = Level::SCALAR;
    let c_all = synthetic_corpus(4);
    let mut c_none = c_all.clone();
    c_none.records.iter_mut().for_each(|r| r.cand.clear());
    let mut c_some = c_all.clone();
    c_some.records.iter_mut().for_each(|r| {
        let n = r.cand.len();
        r.cand = (0..n).map(|i| i + 1 < n.max(2)).collect();
    });
    for policy in [Policy::Visits, Policy::completed_q()] {
        let mk = |cand_mask| AttnSettings {
            seed: 3,
            epochs: 2,
            batch: 8,
            holdout: 0.25,
            policy,
            cand_mask,
            cfg: AttnTrainCfg { model: Cfg::DEFAULT, ..AttnTrainCfg::default() },
            ..AttnSettings::default()
        };
        let digest = |c: &Corpus, cand_mask| {
            let s = mk(cand_mask);
            let d = AttnData::from_corpus(c, &s, None).expect("data");
            fit(lv, &s, &d, |_| {}).expect("fit").digest()
        };
        let want = digest(&c_all, false);
        assert_eq!(digest(&c_all, true), want, "{policy}: every row marked");
        assert_eq!(digest(&c_none, true), want, "{policy}: unmarked");
        assert_eq!(digest(&c_some, false), want, "{policy}: masking off");
        assert_ne!(digest(&c_some, true), want, "{policy}: partial mark");
        let s = mk(true);
        let d = AttnData::from_corpus(&c_some, &s, None).expect("data");
        assert_eq!(d.policy_mask_arena.len(), d.policy_arena.len());
        assert!(d.policy_mask_arena.iter().any(|&m| !m));
    }
}
