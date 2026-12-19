//! End-to-end tests for `gx_train::mlp3::fit`: `ROWS_2` + `--value td:0.7:8`
//! float/QAT, thread invariance (`1 == 4`), `zero_rows2_untrained` masking,
//! `.gxm3` warm-start, and `ROWS_4` keyed tables + `EDGE_DISABLED` `kit::check`.

gx_alloc::install!();

use gx_encode::facts::{CARDLIB_DIM, CardFacts, CardLib};
use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_infer::kit::{check, fixed};
use gx_infer::mlp3::{Cfg, EDGE_DISABLED, FRONT_CARDLIB, FRONT_KEYED, FRONT_KEYED_CARDLIB, FRONT_NO_FACTS};
use gx_simd::Level;
use gx_train::attn::data::AttnData;
use gx_train::corpus::{Corpus, Record};
use gx_train::fit::{LrDecay, Policy, Value};
use gx_train::mlp3::{Mlp3Params, Mlp3Settings, Mlp3TrainCfg, fit, fit_from, load, report};

fn small_cfg(edge_shift: u8, cards: u32, opts: u32) -> Cfg {
    Cfg { d_obj: 8, d_hid: 16, d_opt: 8, d_pol: 8, pool_shift: 2, edge_shift, ctx_shift: 2, opt_shift: 0, cards, opts }
}

fn synthetic_corpus(games: u64, keyed: bool) -> Corpus {
    let (schema, one, mut records) = (if keyed { &ROWS_4 } else { &ROWS_2 }, 10_000u64, Vec::new());
    for g in 0..games {
        let (winner, mut shares) = ((g % 4) as usize, vec![0u64; 4]);
        shares[winner] = one;
        for turn in [1u32, 4, 8] {
            let owned = fixed(schema, ((g + u64::from(turn)) % 2) as u8);
            let mut packed = Vec::new();
            for (bi, (b, &r)) in schema.blocks.iter().zip(&owned.rows).enumerate() {
                let off = schema.offset(bi);
                packed.extend_from_slice(&owned.cells[off..off + b.width() * usize::from(r)]);
            }
            let n_opts = usize::from(owned.n);
            let (mut visits, mut opt_q, mut root) = (vec![1u32; n_opts], vec![2_500i64; n_opts], vec![1_500i64; 4]);
            if n_opts > 0 {
                let best = (g as usize + turn as usize) % n_opts;
                (visits[best], opt_q[best]) = (16, 7_500);
            }
            root[winner] = 5_500;
            records.push(Record {
                keyed,
                seed: 200 + g,
                rotation: 0,
                seat: (turn % 4) as u8,
                end: gx_log::game::End::Over,
                rows: owned.rows,
                cells: packed,
                n: owned.n,
                options: owned.options,
                visits,
                root,
                shares: shares.clone(),
                turn,
                end_turn: 12,
                place2: vec![2, 4, 6, 8],
                left: vec![0, 6, 8, 10],
                opt_q,
                opt_prior: vec![(one / n_opts.max(1) as u64) as u32; n_opts],
                cand: vec![true; n_opts],
            });
        }
    }
    Corpus { seats: 4, one, digests: vec![1], key: 1, cached: false, records }
}

#[test]
fn rows2_td_float_qat_thread_invariant_masked_and_passes_kit() {
    let corpus = synthetic_corpus(10, false);
    let mut s = Mlp3Settings {
        seed: 7,
        epochs: 2,
        float_epochs: 1,
        batch: 8,
        lr: 5e-3,
        lr_decay: LrDecay::Cosine,
        grad_clip: 1.0,
        weight_decay: 1e-3,
        holdout: 0.3,
        threads: 1,
        agree: 8,
        value: Some(Value::td()),
        policy: Policy::Visits,
        cfg: Mlp3TrainCfg { model: small_cfg(0, 0, 0), without_facts: true, ..Mlp3TrainCfg::default() },
        ..Mlp3Settings::default()
    };
    let d = AttnData::from_corpus(&corpus, &s.to_attn_settings(), None).expect("data");
    let mut eps = Vec::new();
    let p1 = fit(Level::SCALAR, &s, &d, |e| eps.push(*e)).expect("fit t1");
    assert_eq!((eps.len(), eps[0].quant, eps[1].quant), (2, false, true));

    s.threads = 4;
    let p4 = fit(Level::SCALAR, &s, &d, |_| {}).expect("fit t4");
    assert_eq!(p1.digest(), p4.digest(), "threads=1 and threads=4 must match");

    let l = p1.layout;
    assert!(p1.dense(l.obj_in).0.chunks_exact(l.obj_in.k).all(|r| r[48..66].iter().all(|&v| v == 0.0)));
    assert!(p1.dense(l.seat_enc).0.chunks_exact(l.seat_enc.k).all(|r| r[28] == 0.0));

    let r = report(Level::SCALAR, &d, &p1, true, "mlp3-fit-test", 2).expect("report");
    assert!(r.agree.observations > 0);
    for lv in Level::detect().available() {
        let m = load(&r.file, lv).expect("load");
        assert_eq!(m.info().front, FRONT_NO_FACTS);
        assert!(check(m.as_ref(), &ROWS_2, &[]).expect("kit").gold);
    }

    let p_ck = Mlp3Params::load_checkpoint(&p1.save_checkpoint()).expect("load ckpt");
    let s1 = Mlp3Settings { epochs: 1, float_epochs: 0, threads: 1, ..s };
    let w1 = fit_from(Level::SCALAR, &s1, &d, p_ck.clone(), |_| {}).expect("warm t1");
    let w4 = fit_from(Level::SCALAR, &Mlp3Settings { threads: 4, ..s1 }, &d, p_ck, |_| {}).expect("warm t4");
    assert_eq!(w1.digest(), w4.digest());
}

#[test]
fn rows4_keyed_tables_and_edge_disabled_fit_and_pass_kit() {
    let corpus = synthetic_corpus(8, true);
    let s = Mlp3Settings {
        seed: 13,
        epochs: 2,
        float_epochs: 1,
        batch: 8,
        lr: 5e-3,
        holdout: 0.25,
        threads: 2,
        agree: 6,
        cfg: Mlp3TrainCfg { model: small_cfg(EDGE_DISABLED, 32, 32), without_facts: false, ..Mlp3TrainCfg::default() },
        ..Mlp3Settings::default()
    };
    let d = AttnData::from_corpus(&corpus, &s.to_attn_settings(), None).expect("data");
    let p = fit(Level::SCALAR, &s, &d, |_| {}).expect("fit rows4");
    let p1 = fit(Level::SCALAR, &Mlp3Settings { threads: 1, ..s }, &d, |_| {}).expect("fit rows4 t1");
    assert_eq!(p.digest(), p1.digest(), "keyed rows/4 fit must match across thread counts");
    let l = p.layout;
    assert!(p.slice(l.card_table).iter().any(|&v| v != 0.0) && p.slice(l.opt_table).iter().any(|&v| v != 0.0));
    let mut q_ref = gx_train::mlp3::Mlp3Quant::new(&Mlp3Params::init(l.cfg, 1).expect("init")).expect("q0");
    let active_c: Vec<usize> = (0..l.cfg.cards as usize)
        .filter(|&r| p.slice(l.card_table)[r * l.cfg.d_obj..(r + 1) * l.cfg.d_obj].iter().any(|&v| v != 0.0))
        .collect();
    let active_o: Vec<usize> = (0..l.cfg.opts as usize)
        .filter(|&r| p.slice(l.opt_table)[r * l.cfg.d_opt..(r + 1) * l.cfg.d_opt].iter().any(|&v| v != 0.0))
        .collect();
    q_ref.refresh_at(Level::detect(), &p, true, Some([&active_c, &active_o])).expect("refresh_at");
    let q_new = gx_train::mlp3::Mlp3Quant::new(&p).expect("q_new");
    assert_eq!(q_ref.deq.digest(), q_new.deq.digest());
    assert_eq!(q_ref.payloads(), q_new.payloads());
    let r = report(Level::SCALAR, &d, &p, false, "mlp3-rows4-test", 2).expect("report");
    let m = load(&r.file, Level::detect()).expect("load");
    assert_eq!(m.info().front, FRONT_KEYED);
    assert!(check(m.as_ref(), &ROWS_4, &[]).expect("kit").gold);
}

#[test]
fn grad_clip_is_thread_count_invariant_across_rows2_and_rows4() {
    for (keyed, cards, opts) in [(false, 0u32, 0u32), (true, 32, 32)] {
        let corpus = synthetic_corpus(10, keyed);
        let base = Mlp3Settings {
            seed: 19,
            epochs: 2,
            float_epochs: 1,
            batch: 6,
            lr: 5e-3,
            grad_clip: 0.05,
            holdout: 0.2,
            agree: 4,
            cfg: Mlp3TrainCfg {
                model: small_cfg(EDGE_DISABLED, cards, opts),
                without_facts: !keyed,
                ..Mlp3TrainCfg::default()
            },
            ..Mlp3Settings::default()
        };
        let d = AttnData::from_corpus(&corpus, &base.to_attn_settings(), None).expect("data");
        let d1 = fit(Level::SCALAR, &Mlp3Settings { threads: 1, ..base }, &d, |_| {}).expect("t1").digest();
        for th in [3, 8] {
            let dt = fit(Level::SCALAR, &Mlp3Settings { threads: th, ..base }, &d, |_| {}).expect("th").digest();
            assert_eq!(d1, dt, "grad_clip digest mismatch (keyed={keyed}, threads={th})");
        }
    }
}

fn synthetic_cardlib_facts(keys: &[i32]) -> CardFacts {
    let mut entries: Vec<(i32, [u8; CARDLIB_DIM])> = keys
        .iter()
        .enumerate()
        .map(|(i, &k)| {
            let mut v = [0u8; CARDLIB_DIM];
            for (j, b) in v.iter_mut().enumerate() {
                *b = ((i * 17 + j * 5 + 3) % 128) as u8;
            }
            (k, v)
        })
        .collect();
    entries.sort_by_key(|&(k, _)| k);
    entries.dedup_by_key(|e| e.0);
    let mut gxcl = Vec::with_capacity(24 + entries.len() * (4 + CARDLIB_DIM));
    gxcl.extend_from_slice(b"GXCL");
    gxcl.extend_from_slice(&1u32.to_le_bytes());
    gxcl.extend_from_slice(&(CARDLIB_DIM as u32).to_le_bytes());
    gxcl.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    gxcl.extend_from_slice(&0xabcd_ef01_2345_6789u64.to_le_bytes());
    for &(ck, ref v) in &entries {
        gxcl.extend_from_slice(&ck.to_le_bytes());
        gxcl.extend_from_slice(v);
    }
    let lib = std::sync::Arc::new(CardLib::parse(&gxcl).expect("parse GXCL"));
    let book = gx_bench::prog::Book::new().expect("book");
    let uniq_keys: Vec<i32> = entries.iter().map(|&(k, _)| k).collect();
    CardFacts::build(&book, uniq_keys.len() as u16)
        .with_keys(&uniq_keys)
        .expect("keys")
        .with_cardlib_shared(lib)
}

#[test]
fn rows4_corpus_trains_front6_and_front7_with_cardlib_drop_thread_invariant_and_passes_kit() {
    let corpus = synthetic_corpus(10, true);
    // Collect positive keys present in the synthetic ROWS_4 corpus so CardLib hits real rows.
    let mut keys = Vec::new();
    let mut cells = vec![0i32; ROWS_4.cells()];
    let (oo, ow) = (ROWS_4.offset(2), ROWS_4.blocks[2].width());
    for r in &corpus.records {
        r.write_cells(&mut cells);
        for i in 0..usize::from(r.rows[2]) {
            let ck = cells[oo + i * ow + 2];
            if ck > 0 {
                keys.push(ck);
            }
        }
    }
    if keys.is_empty() {
        keys.push(1);
    }
    let facts = synthetic_cardlib_facts(&keys);

    for (cards, opts, want_front, schema) in [
        (0u32, 0u32, FRONT_CARDLIB, &ROWS_2),
        (32, 32, FRONT_KEYED_CARDLIB, &ROWS_4),
    ] {
        let base = Mlp3Settings {
            seed: 23,
            epochs: 2,
            float_epochs: 1,
            batch: 8,
            lr: 5e-3,
            lr_decay: LrDecay::Cosine,
            grad_clip: 1.0,
            weight_decay: 1e-3,
            holdout: 0.3,
            threads: 1,
            agree: 6,
            value: Some(Value::td()),
            policy: Policy::Visits,
            cfg: Mlp3TrainCfg {
                model: small_cfg(0, cards, opts),
                without_facts: false,
                cardlib: true,
                cardlib_drop: 0.25,
                ..Mlp3TrainCfg::default()
            },
            ..Mlp3Settings::default()
        };
        let d = AttnData::from_corpus(&corpus, &base.to_attn_settings(), Some(&facts))
            .expect("ROWS_4 corpus with CardLib facts loads");
        assert!(d.keyed);
        let p1 = fit(Level::SCALAR, &base, &d, |_| {}).expect("fit t1");
        let p4 = fit(
            Level::SCALAR,
            &Mlp3Settings { threads: 4, ..base },
            &d,
            |_| {},
        )
        .expect("fit t4");
        assert_eq!(
            p1.digest(),
            p4.digest(),
            "front={want_front} cardlib_drop must be thread-count invariant"
        );
        assert_eq!(p1.obj_dim(), 136);
        // Verify neither FaceFacts (48..66) nor CardLib (72..136) columns were masked out.
        assert!(
            p1.dense(p1.layout.obj_in)
                .0
                .as_chunks::<136>()
                .0
                .iter()
                .any(|row| row[48..66].iter().any(|&v| v != 0.0)
                    && row[72..136].iter().any(|&v| v != 0.0)),
            "front={want_front} must retain FaceFacts and CardLib weights"
        );
        let r = report(Level::SCALAR, &d, &p1, false, "mlp3-cardlib-test", 2).expect("report");
        assert!(r.agree.observations > 0);
        for lv in Level::detect().available() {
            let m = load(&r.file, lv).expect("load");
            assert_eq!(m.info().front, want_front);
            assert_eq!(m.info().encoder, schema.name);
            assert!(
                check(m.as_ref(), schema, &[]).expect("kit").gold,
                "front={want_front} failed kit at {}",
                lv.name()
            );
        }
    }
}

fn write_gxtrain_file(
    path: &std::path::Path,
    schema: &gx_encode::Schema,
    seats: u8,
    recs: &[gx_train::corpus::Record],
) {
    use gx_log::train::{Cand, Decision, Ending, Header, Shape, Writer};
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
        encoder: schema.name.to_owned(),
        hash: schema.hash(),
        seats,
        one: 65_536,
        blocks: schema.blocks.iter().map(shape).collect(),
        options: shape(&schema.options),
    };
    let mut raw = Vec::new();
    gx_log::train::header(&h, &mut raw);
    let mut w = Writer::default();
    let mut cells = vec![0i32; schema.cells()];
    for (idx, r) in recs.iter().enumerate() {
        r.write_cells(&mut cells);
        let cands: Vec<Cand> = (0..r.n.min(2))
            .map(|o| Cand {
                option: o,
                visits: 10,
                prior: 32_768,
                q: 16_384,
            })
            .collect();
        let d = Decision {
            at: idx as u64,
            turn: r.turn,
            seat: r.seat,
            choice: 0,
            rows: &r.rows,
            cells: &cells,
            options: &r.options,
            cands: &cands,
            value: &r.root,
        };
        w.sample(&h, &d).expect("sample");
    }
    w.finish(
        &h,
        &Ending {
            seed: 1,
            rotation: 0,
            end: gx_log::game::End::Over,
            turn: 10,
            place2: vec![2; usize::from(seats)],
            shares: vec![65_536u64 / u64::from(seats); usize::from(seats)],
            left: vec![0; usize::from(seats)],
        },
        &mut raw,
    )
    .expect("finish");
    std::fs::write(path, &raw).expect("write gxtrain");
}

#[test]
fn front6_on_rows4_corpus_matches_across_fit_agreement_score_and_eval_corpus() {
    use gx_encode::rows::v3::OBJ3_CARDLIB_DIM;
    use gx_infer::model::POT;
    use gx_train::eval_corpus::eval_corpus_with_facts;
    use gx_train::mlp3::cli::load_model_with_facts;
    use gx_train::mlp3::fwd::{Mlp3Work, forward};
    use gx_train::mlp3::{
        EncodeOpts, Mlp3Input, Mlp3Quant, Mlp3Target, agreement_with, export_gxnet2,
    };
    use gx_train::score::table_with_facts;
    use std::sync::Arc;

    // Build a ROWS_4 corpus whose object card keys are strictly above u16::MAX,
    // so any accidental u16 truncation in front=6 would zero out FaceFacts & CardLib.
    let mut corpus_r4 = synthetic_corpus(4, true);
    let big_keys = [0x1234_5678i32, 0x2345_6789i32, 0x3456_789ai32];
    let mut cells = vec![0i32; ROWS_4.cells()];
    let (oo, ow) = (ROWS_4.offset(2), ROWS_4.blocks[2].width());
    for r in &mut corpus_r4.records {
        r.write_cells(&mut cells);
        for i in 0..usize::from(r.rows[2]) {
            cells[oo + i * ow + 2] = big_keys[i % big_keys.len()];
        }
        let mut packed = Vec::new();
        for (b, blk) in ROWS_4.blocks.iter().enumerate() {
            let w = blk.width();
            let off = ROWS_4.offset(b);
            let n = usize::from(r.rows[b]);
            packed.extend_from_slice(&cells[off..off + n * w]);
        }
        r.cells = packed;
    }
    let facts = Arc::new(synthetic_cardlib_facts(&big_keys));

    let cfg6 = small_cfg(0, 0, 0);
    let p6 = gx_train::mlp3::Mlp3Params::init_with_obj_dim(cfg6, OBJ3_CARDLIB_DIM, 31)
        .expect("init f6");
    let net6 = export_gxnet2(&p6, "f6-parity", corpus_r4.seats, false).expect("export f6");
    let q6 = Mlp3Quant::new(&p6).expect("quant f6");

    let dir = std::env::temp_dir().join(format!("gx_f6_r4_parity_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let (r4_path, r2_path, net6_path, net7_path, eval_out) = (
        dir.join("r4.gxtrain"),
        dir.join("r2.gxtrain"),
        dir.join("f6.gxn"),
        dir.join("f7.gxn"),
        dir.join("f6.eval.bin"),
    );
    let n_check = corpus_r4.records.len().min(6);
    write_gxtrain_file(&r4_path, &ROWS_4, corpus_r4.seats, &corpus_r4.records[..n_check]);
    let corpus_r2 = synthetic_corpus(2, false);
    write_gxtrain_file(&r2_path, &ROWS_2, corpus_r2.seats, &corpus_r2.records[..2]);
    std::fs::write(&net6_path, &net6).expect("write net6");
    let sum = eval_corpus_with_facts(
        &net6_path,
        &r4_path,
        n_check,
        &eval_out,
        Level::detect(),
        true,
        Some(Arc::clone(&facts)),
    )
    .expect("eval-corpus f6 on r4");
    assert_eq!(sum.samples, n_check);
    let raw = std::fs::read(&eval_out).expect("read eval bin");

    // 2) score on ROWS_4 with front=6 net.
    let tsv = table_with_facts(
        std::slice::from_ref(&r4_path),
        &[("f6".to_owned(), net6.clone())],
        Level::SCALAR,
        Some(Arc::clone(&facts)),
    )
    .expect("score f6 on r4");
    let score_lines: Vec<&str> = tsv.lines().skip(1).collect();

    // 3) Compare eval-corpus outputs, score outputs, and fit's QAT forward on each record!
    let mut pos = 0usize;
    let mut work = Mlp3Work::default();
    let tcfg = Mlp3TrainCfg {
        model: cfg6,
        quant: true,
        cardlib: true,
        without_facts: false,
        ..Mlp3TrainCfg::default()
    };
    let q16_to_nat = (core::f64::consts::LN_2 / 65536.0) as f32;
    let opts = EncodeOpts {
        table_keyed: false,
        cardlib: true,
        obs_keyed: true,
        use_facts: true,
    };
    let mut obs_list = Vec::new();
    for (idx, rec) in corpus_r4.records.iter().take(n_check).enumerate() {
        rec.write_cells(&mut cells);
        let obs = gx_infer::model::Obs {
            cells: &cells,
            rows: &rec.rows,
            options: &rec.options,
            n: rec.n,
        };
        let inp = Mlp3Input::new_opts(&obs, usize::from(corpus_r4.seats), Some(&facts), opts)
            .expect("encode f6 r4");
        forward(
            Level::SCALAR,
            &tcfg,
            (&p6, Some(&q6)),
            (&inp, &Mlp3Target::default()),
            &mut work,
        )
        .expect("qat fwd");

        let read_i32 = |at: &mut usize| -> i32 {
            let v = i32::from_le_bytes(raw[*at..*at + 4].try_into().unwrap());
            *at += 4;
            v
        };
        let ns = read_i32(&mut pos) as usize;
        let eval_shares: Vec<i32> = (0..ns).map(|_| read_i32(&mut pos)).collect();
        let no = read_i32(&mut pos) as usize;
        let eval_logits: Vec<i32> = (0..no).map(|_| read_i32(&mut pos)).collect();
        assert_eq!(eval_shares.len(), usize::from(corpus_r4.seats));
        assert_eq!(eval_logits.len(), usize::from(rec.n));
        // Match between QAT forward (fit) and eval-corpus:
        for (a, b) in work.val_probs.iter().zip(&eval_shares) {
            let pi = *b as f32 / POT as f32;
            assert!(
                (*a - pi).abs() < 2e-3,
                "sample {idx}: fit QAT prob {a} != eval-corpus {pi}"
            );
        }
        for (a, b) in work.pol_logits[..no].iter().zip(&eval_logits) {
            let li = *b as f32 * q16_to_nat;
            assert!(
                (*a - li).abs() < 2e-4,
                "sample {idx}: fit QAT logit {a} != eval-corpus {li}"
            );
        }
        // Score TSV matches eval-corpus seat-0 share to 5 decimal places:
        let score_col = score_lines[idx].rsplit('\t').next().unwrap();
        let want_score = format!("{:.5}", f64::from(eval_shares[0]) / f64::from(POT));
        assert_eq!(score_col, want_score, "sample {idx}: score != eval-corpus");

        obs_list.push(gx_infer::kit::Owned {
            cells: cells.clone(),
            rows: rec.rows.clone(),
            options: rec.options.clone(),
            n: rec.n,
        });
    }

    // 4) agreement_with exercises FaceFacts + CardLib via eval_keyed_obs.
    let m6 = load_model_with_facts(&net6, Level::SCALAR, Some(Arc::clone(&facts))).expect("load f6");
    let obs_refs: Vec<_> = obs_list.iter().map(gx_infer::kit::Owned::obs).collect();
    let ag = agreement_with(
        Level::SCALAR,
        &p6,
        m6.as_ref(),
        &obs_refs,
        Some(&facts),
        true,
        false,
    )
    .expect("agreement_with");
    assert_eq!(ag.observations as usize, n_check);

    // 5) front=7 (ROWS_4) net MUST reject unkeyed ROWS_2 corpus in both eval-corpus and score.
    let cfg7 = small_cfg(0, 16, 16);
    let p7 = gx_train::mlp3::Mlp3Params::init_with_obj_dim(cfg7, OBJ3_CARDLIB_DIM, 32)
        .expect("init f7");
    let net7 = export_gxnet2(&p7, "f7-req", corpus_r2.seats, false).expect("export f7");
    std::fs::write(&net7_path, &net7).expect("write net7");
    assert!(
        eval_corpus_with_facts(
            &net7_path,
            &r2_path,
            2,
            &eval_out,
            Level::SCALAR,
            false,
            Some(Arc::clone(&facts)),
        )
        .is_err(),
        "eval-corpus must reject front=7 net on unkeyed ROWS_2 corpus"
    );
    assert!(
        table_with_facts(
            std::slice::from_ref(&r2_path),
            &[("f7".to_owned(), net7)],
            Level::SCALAR,
            Some(facts),
        )
        .is_err(),
        "score must reject front=7 net on unkeyed ROWS_2 corpus"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cli_end_to_end_cardlib_front6_and_front7_fit_kit_and_warm_start() {
    use gx_encode::Registry;
    use gx_encode::facts::CARDLIB_DIM;
    use gx_encode::rows::{ROWS_4, SEAT2_W};
    use gx_infer::file::Archs;
    use gx_infer::kit::fixed;
    use gx_log::game::End;
    use gx_log::train::{self as rec, Cand, Decision, Ending, Header, Shape, Writer};
    use gx_train::attn::AttnTrainCfg;
    use gx_train::fit::Settings;
    use gx_train::mlp3::cli::{Mlp3Cli, Mlp3FlagSet, build_settings, load_facts_and_cardlib, run_cli};

    let base = std::env::var_os("TEST_TMPDIR")
        .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(Into::into))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("gx-train-cli-cardlib-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");

    let corpus4 = dir.join("run4.gxtrain");
    {
        const POT: u64 = 65_536;
        let shape = |b: &gx_encode::schema::Block| Shape {
            name: b.name.to_owned(),
            width: b.width() as u16,
            max: b.rows.max() as u16,
        };
        let h = Header {
            commit: "test".to_owned(),
            cards: "none".to_owned(),
            label: "fixture4".to_owned(),
            record: 0,
            encoder: ROWS_4.name.to_owned(),
            hash: ROWS_4.hash(),
            seats: 4,
            one: POT,
            blocks: ROWS_4.blocks.iter().map(shape).collect(),
            options: shape(&ROWS_4.options),
        };
        let (mut buf, mut w) = (Vec::new(), Writer::default());
        rec::header(&h, &mut buf);
        let mut x = fixed(&ROWS_4, 0);
        for s in 0..usize::from(x.rows[1]) {
            x.cells[ROWS_4.offset(1) + s * usize::from(SEAT2_W)] = s as i32;
        }
        let cands = [Cand {
            option: 0,
            visits: 4,
            prior: (POT / 2) as u32,
            q: 1_000,
        }];
        let value = [POT as i64 / 4; 4];
        for g in 1..=8u64 {
            let d = Decision {
                at: 0,
                turn: 1,
                seat: 0,
                choice: 0,
                rows: &x.rows,
                cells: &x.cells,
                options: &x.options,
                cands: &cands,
                value: &value,
            };
            w.sample(&h, &d).expect("sample");
            let end = Ending {
                seed: g,
                rotation: 0,
                end: End::Over,
                turn: 2,
                place2: vec![2, 5, 5, 5],
                shares: vec![POT, 0, 0, 0],
                left: vec![0; 4],
            };
            w.finish(&h, &end, &mut buf).expect("game");
        }
        std::fs::write(&corpus4, buf).expect("write rows4 corpus");
    }

    let cardlib_path = dir.join("lib.bin");
    {
        let mut gxcl = Vec::with_capacity(24 + 2 * (4 + CARDLIB_DIM));
        gxcl.extend_from_slice(b"GXCL");
        gxcl.extend_from_slice(&1u32.to_le_bytes());
        gxcl.extend_from_slice(&(CARDLIB_DIM as u32).to_le_bytes());
        gxcl.extend_from_slice(&2u32.to_le_bytes());
        gxcl.extend_from_slice(&0x1234_5678u64.to_le_bytes());
        for (k, v) in [(1i32, [11u8; CARDLIB_DIM]), (2i32, [22u8; CARDLIB_DIM])] {
            gxcl.extend_from_slice(&k.to_le_bytes());
            gxcl.extend_from_slice(&v);
        }
        std::fs::write(&cardlib_path, gxcl).expect("write cardlib");
    }

    let reg = Registry::builtin();
    let archs = Archs::for_level(Level::SCALAR);
    for (tag, cards, opts) in [("m3_f6", 0usize, 0usize), ("m3_f7", 32, 32)] {
        let net = dir.join(format!("{tag}.gxn"));
        let mut base_s = Settings {
            epochs: 1,
            float_epochs: 0,
            batch: 4,
            holdout: 0.3,
            threads: 1,
            ..Settings::default()
        };
        (base_s.dims.emb, base_s.dims.hid, base_s.dims.cards, base_s.dims.opts) =
            (16, 32, cards, opts);
        let flags = Mlp3FlagSet {
            epochs: true,
            float_epochs: true,
            width: true,
            cardlib: true,
            cardlib_drop: Some(0.25),
            ..Mlp3FlagSet::default()
        };
        let settings = build_settings(&base_s, &AttnTrainCfg::default(), &flags).expect("settings");
        let facts = load_facts_and_cardlib(false, None, Some(&cardlib_path)).expect("facts");
        run_cli(Mlp3Cli {
            files: std::slice::from_ref(&corpus4),
            eval_files: &[],
            out: &net,
            name: Some(tag),
            init: None,
            facts: facts.clone(),
            settings,
        })
        .expect("fit cardlib");
        gx_infer::tool::run(
            &["kit".to_owned(), net.to_str().expect("utf-8").to_owned()],
            &reg,
            &archs,
        )
        .expect("gxnet kit accepts cardlib mlp/3 net");
        let ck = net.with_extension("gxm3");
        run_cli(Mlp3Cli {
            files: std::slice::from_ref(&corpus4),
            eval_files: &[],
            out: &net,
            name: Some(tag),
            init: Some(&ck),
            facts,
            settings,
        })
        .expect("warm fit cardlib");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
