//! The store header's live-duration counts (01-header.toml `ce_clock`,
//! `ce_watch`; 06 "Durations"; D-P3, #392): `CeAdd` and `CeEnd` keep the
//! number of live `ce` records whose duration ends only at a named point
//! (clock) and of those tested at every check (watch); rollback restores
//! both bytes; the recount agrees at every step; a refused fold leaves them
//! (CR 611.2a, 611.2b, 514.2).

gx_alloc::install!();

use gx_state::event::emit::{RECORD_WORDS, dur, record_to_words};
use gx_state::event::verify::{CeCounts, ce_live};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4;

type St = n4::Store;
type Dv = n4::Derived;

fn add<J: Journal>(g: &mut St, d: &mut Dv, k: u32, kind: u8) -> bool {
    let r = CeRecord {
        dur_kind: kind,
        ..CeRecord::ZERO
    };
    let mut p = [0u16; RECORD_WORDS];
    assert!(record_to_words(&r, &mut p));
    let ev = Event::new(K::CeAdd, 0).with_c(k);
    emit::<J, (), St>(g, d, &mut (), &ev, &p).is_ok()
}

fn end<J: Journal>(g: &mut St, d: &mut Dv, k: u32) -> bool {
    let ev = Event::new(K::CeEnd, 0).with_c(k);
    emit::<J, (), St>(g, d, &mut (), &ev, &[]).is_ok()
}

fn counts(g: &St) -> (u16, u16) {
    (g.header.ce_clock, g.header.ce_watch)
}

/// The header's counts equal a recount of the live records.
fn agrees(g: &St) {
    assert_eq!(g.ce_counts(), Ok(()));
    assert_eq!(counts(g), ce_live(&g.ce, &g.ce_free));
}

/// `is_clock` names the kinds that end only at a named point; a value
/// past the table counts as watched, so it is never skipped.
#[test]
fn the_clock_kinds_are_the_named_points() {
    for k in 0..=8u8 {
        let clock = matches!(
            k,
            dur::END_OF_TURN | dur::UNTIL_STEP | dur::UNTIL_YOUR_NEXT_TURN | dur::END_OF_COMBAT | dur::NEXT_TURN_OF
        );
        assert_eq!(dur::is_clock(k), clock, "kind {k}");
    }
    assert!(dur::is_clock(dur::DURING_NEXT_TURN_OF));
    assert!(dur::is_clock(dur::DURING_ADDED_COMBAT) && dur::asleep(dur::DURING_ADDED_COMBAT));
    assert!(!dur::is_clock(u8::MAX));
}

/// Every kind 0..=6 adds to its class and its end takes it away; rollback
/// under an open mark restores both counts byte for byte; a `CeEnd` of a
/// free row is refused and leaves the counts.
#[test]
fn adds_and_ends_keep_the_counts_and_rollback_restores_them() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    assert_eq!(counts(&g), (0, 0));
    let mut want = (0u16, 0u16);
    for k in 0..=6u8 {
        assert!(add::<NoJournal>(&mut g, &mut d, u32::from(k), k));
        if dur::is_clock(k) {
            want.0 += 1;
        } else {
            want.1 += 1;
        }
        assert_eq!(counts(&g), want, "after adding kind {k}");
        agrees(&g);
    }
    assert_eq!(want, (4, 3));
    // A refused add (a used row) and a refused end (a free row) change nothing.
    assert!(!add::<NoJournal>(&mut g, &mut d, 3, dur::END_OF_TURN));
    assert!(!end::<NoJournal>(&mut g, &mut d, 40));
    assert_eq!(counts(&g), (4, 3));
    // Under a mark: an add and two ends, then rollback.
    let before = g.header;
    let h = open_mark::<Undo, (), St>(&mut g, &()).expect("mark");
    assert!(add::<Undo>(&mut g, &mut d, 9, dur::WHILE_CONTROLLED));
    assert!(end::<Undo>(&mut g, &mut d, 1));
    assert!(end::<Undo>(&mut g, &mut d, 3));
    assert_eq!(counts(&g), (3, 3));
    agrees(&g);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).expect("rollback");
    assert_eq!(g.header, before, "the header is byte-equal after rollback");
    agrees(&g);
    for k in 0..=6u32 {
        assert!(end::<NoJournal>(&mut g, &mut d, k));
        agrees(&g);
    }
    assert_eq!(counts(&g), (0, 0));
    assert!(!end::<NoJournal>(&mut g, &mut d, 0), "a free row");
    assert_eq!(counts(&g), (0, 0));
    assert_eq!(armed.disarm(), 0);
}

/// A header that disagrees with the records is found by the recount.
#[test]
fn the_recount_finds_a_stale_count() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    assert!(add::<NoJournal>(&mut g, &mut d, 5, dur::INDEFINITE));
    agrees(&g);
    g.header.ce_watch = 0;
    assert_eq!(g.ce_counts(), Err((0, 1)));
}

/// CR 113.11: a record that leaves nothing out has the bytes it always had, for each layer code; one that
/// does says its layer and what it leaves out, and the words that carry it are read back whole.
#[test]
fn a_record_says_what_it_leaves_out_and_else_keeps_its_bytes() {
    use gx_state::event::emit::{
        LEAVES_OUT, leaving_out, left_out, record_from_bytes, record_layer, record_to_bytes,
    };
    for layer in 0..LEAVES_OUT {
        let r = CeRecord {
            layer,
            regs: [3, -4, 5],
            ..CeRecord::ZERO
        };
        let same = leaving_out(r, 0);
        assert_eq!(record_to_bytes(&same), record_to_bytes(&r));
        assert_eq!((record_layer(&same), left_out(&same)), (layer, 0));
        for code in 1..=u8::MAX {
            let less = record_from_bytes(&record_to_bytes(&leaving_out(r, code)));
            assert_eq!((record_layer(&less), left_out(&less)), (layer, code));
            assert_eq!(less.regs[..2], r.regs[..2]);
        }
    }
}
