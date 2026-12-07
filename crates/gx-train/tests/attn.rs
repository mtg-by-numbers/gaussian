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
                seed: 100 + g,
                rotation: 0,
                seat: (turn % 4) as u8,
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
fn end_to_end_train_export_kit_check_and_determinism() {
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
