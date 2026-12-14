//! `#5174`: the `C` record (and its verbose `F` bytes) carries each
//! battlefield permanent's layer results, follows its `S`, and is written only
//! when asked (CR 613.4c: a -1/-1 counter changes toughness in layer 7c).

use gx_bench::transition::n4::{Dv, St};
use gx_oracle::trace::{PermChars, chars_hash, parse_chars};
use gx_prog::format::FormatId;
use gx_state::event::{EmitStore, Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_view::sba_cand::counter;

use super::super::super::{CanonKind, CanonRunCfg, start_engine};
use super::sync_tests::create_permanent;
use super::test_session;
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};
use crate::self_check::{StandInBook, standin_decks};

/// The `(hash, bytes)` of the last `C` and `F` lines of `trace`.
fn last_chars(trace: &str) -> (u64, String) {
    let hash = trace.lines().rev().find_map(|l| parse_chars(l).ok());
    let raw = trace.lines().rev().find_map(|l| l.strip_prefix("F\t"));
    (
        hash.expect("a C record").chars_hash,
        raw.expect("an F record")
            .rsplit('\t')
            .next()
            .unwrap()
            .to_owned(),
    )
}

#[test]
fn a_permanent_layer_result_changes_the_chars_record_and_only_it() {
    let book = StandInBook::new();
    let (cmd, main, expanded) = standin_decks();
    let seats: Vec<SeatDeck<'_>> = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"]
        .iter()
        .map(|&file_name| SeatDeck {
            file_name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy: CanonKind::Fixed,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: true,
        max_turns: 2,
        max_decisions: 10_000,
        seats: &seats,
        facts: None,
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    start_engine(&mut g, &mut d, &mut x, &book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(&mut g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let mut sess = test_session(
        &mut g,
        &mut d,
        &mut x,
        &book,
        CanonKind::Fixed,
        true,
        None,
        sg,
        refs,
    );
    sess.out.verbose = true;
    let slot = create_permanent(&mut sess, 2, 0, 300);
    sess.refs.sync_created(sess.g);

    // Off by default: no C, no F, the same S.
    let s0 = sess.emit_sync();
    assert!(!sess.out.trace.contains("\nC\t") && !sess.out.trace.contains("\nF\t"));

    sess.out.chars = true;
    sess.emit_sync();
    let (h0, bytes0) = last_chars(&sess.out.trace);
    let r = sess.refs.ref_of(sess.g, slot).expect("ref");
    let plain = PermChars {
        obj_ref: r,
        power: 2,
        toughness: 2,
        types: 0x02,
        colours: 0x01,
    };
    assert_eq!(
        bytes0,
        "0100".to_owned() + &format!("{:02x}{:02x}", r & 255, r >> 8) + "02000200" + "0201"
    );
    assert_eq!(
        h0,
        chars_hash(&[plain]),
        "a plain 2/2 creature, bytes {bytes0}"
    );

    // A -1/-1 counter: toughness 1 (power 1) in the C record; the S record's
    // hash moves too (its counter field).
    let obj = ObjRef {
        slot,
        incarnation: EmitStore::regions(sess.g).slots[usize::from(slot)].incarnation,
    };
    let add = Event::new(EventKind::AddCounters, 301)
        .with_a(obj.to_u32())
        .with_c(u32::from(counter::MINUS_ONE) | 1 << 8);
    emit::<NoJournal, (), St>(sess.g, sess.d, &mut (), &add, &[]).expect("counter");
    let s1 = sess.emit_sync();
    let (h1, _) = last_chars(&sess.out.trace);
    let small = PermChars {
        power: 1,
        toughness: 1,
        ..plain
    };
    assert_eq!(h1, chars_hash(&[small]));
    assert_ne!(h0, h1);
    assert_ne!(s0, s1);

    // Phased out, it is treated as though it does not exist (CR 702.26b):
    // no entry, as partner B's battlefield holds none.
    let out = Event::new(EventKind::PhaseOut, 302).with_a(obj.to_u32());
    emit::<NoJournal, (), St>(sess.g, sess.d, &mut (), &out, &[]).expect("phase out");
    sess.emit_sync();
    let (h2, bytes2) = last_chars(&sess.out.trace);
    assert_eq!((h2, bytes2.as_str()), (chars_hash(&[]), "0000"));
}
