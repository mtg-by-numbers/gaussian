//! Tests for `gx_train::mlp3::input` (`ROWS_2`, `ROWS_4` keyed tables, `EdgesV3`,
//! buffer reuse, and streaming `ObsArena` decode via `encode_data_sample`).

gx_alloc::install!();

use gx_encode::rows::v3::{OBJ3_DIM, OPT3_DIM, SEAT3_DIM};
use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_infer::kit::fixed;
use gx_infer::mlp::dims::{object_key, option_key};
use gx_infer::mlp::front::At;
use gx_train::attn::fit::{AttnData, AttnSettings};
use gx_train::corpus::{Corpus, Record};
use gx_train::mlp3::{Mlp3Input, Mlp3InputScratch, Mlp3Target, encode_data_sample};

fn tiny_corpus(keyed: bool) -> Corpus {
    let schema = if keyed { &ROWS_4 } else { &ROWS_2 };
    let mut records = Vec::new();
    for sample in 0u8..4 {
        let owned = fixed(schema, sample);
        let mut packed = Vec::new();
        for (bi, (b, &r)) in schema.blocks.iter().zip(&owned.rows).enumerate() {
            let off = schema.offset(bi);
            packed.extend_from_slice(&owned.cells[off..off + b.width() * usize::from(r)]);
        }
        let n_opts = usize::from(owned.n);
        records.push(Record {
            keyed,
            seed: 50 + u64::from(sample),
            rotation: 0,
            seat: sample % 4,
            end: gx_log::game::End::Over,
            rows: owned.rows,
            cells: packed,
            n: owned.n,
            options: owned.options,
            visits: vec![1; n_opts],
            root: vec![2_500; 4],
            shares: vec![10_000, 0, 0, 0],
            turn: 1 + u32::from(sample),
            end_turn: 10,
            place2: vec![2, 4, 6, 8],
            left: vec![0, 5, 7, 9],
            opt_q: vec![2_500; n_opts],
            opt_prior: vec![1_000; n_opts],
            cand: vec![true; n_opts],
        });
    }
    Corpus {
        seats: 4,
        one: 10_000,
        digests: vec![1],
        key: 1,
        cached: false,
        records,
    }
}

#[test]
fn encode_rows2_and_rows4_keys_reuse_and_truncate_seats() {
    let at = At::default();
    let mut sc = Mlp3InputScratch::default();

    for keyed in [false, true] {
        let schema = if keyed { &ROWS_4 } else { &ROWS_2 };
        for sample in 0u8..4 {
            let owned = fixed(schema, sample);
            let obs = owned.obs();
            let fresh = Mlp3Input::new(&obs, 4, None, keyed).expect("new");
            sc.input
                .encode_into(&obs, 4, None, keyed, &mut sc.target_seats)
                .expect("encode_into");
            assert_eq!(sc.input, fresh, "keyed={keyed} sample={sample}");
            assert_eq!(fresh.seat.len(), fresh.seats * SEAT3_DIM);
            assert_eq!(fresh.feats.len(), fresh.objs * OBJ3_DIM);
            assert_eq!(fresh.opt.len(), fresh.opts * OPT3_DIM);
            assert_eq!(fresh.obj_attached.len(), fresh.objs);
            assert_eq!(fresh.obj_blocking.len(), fresh.objs);
            assert_eq!(fresh.obj_attack_seat.len(), fresh.objs);
            if keyed {
                assert_eq!(fresh.keys.len(), fresh.objs);
                assert_eq!(fresh.opt_keys.len(), fresh.opts);
                for (i, &k) in fresh.keys.iter().enumerate() {
                    assert_eq!(k, object_key(&at, &obs, i));
                }
                for (j, &kv) in fresh.opt_keys.iter().enumerate() {
                    assert_eq!(kv, option_key(&at, &obs, j, fresh.objs));
                }
            } else {
                assert!(fresh.keys.is_empty() && fresh.opt_keys.is_empty());
            }
        }
    }

    let obs = fixed(&ROWS_2, 0);
    let capped = Mlp3Input::new(&obs.obs(), 2, None, false).expect("cap seats");
    assert_eq!(capped.seats, 2);
    assert_eq!(capped.seat.len(), 2 * SEAT3_DIM);
    let _t = Mlp3Target::default();
}

#[test]
fn encode_data_sample_matches_direct_encode_for_rows2_and_rows4() {
    for keyed in [false, true] {
        let corpus = tiny_corpus(keyed);
        let s = AttnSettings {
            holdout: 0.0,
            stride: 1,
            agree: 0,
            ..AttnSettings::default()
        };
        let data = AttnData::from_corpus(&corpus, &s, None).expect("from_corpus");
        assert_eq!(data.obs.len(), corpus.records.len());

        let schema = if keyed { &ROWS_4 } else { &ROWS_2 };
        let mut sc = Mlp3InputScratch::default();
        for idx in 0..data.obs.len() {
            encode_data_sample(&data, idx, keyed, &mut sc).expect("encode_data_sample");
            let owned = fixed(schema, idx as u8);
            let direct = Mlp3Input::new(&owned.obs(), 4, None, keyed).expect("direct");
            assert_eq!(sc.input, direct, "keyed={keyed} idx={idx}");
        }
    }
}
