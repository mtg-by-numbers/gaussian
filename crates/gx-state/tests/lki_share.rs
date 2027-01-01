//! LKI rows held by pending triggers (CR 603.10a, 608.2h; D17): a
//! self-triggering look-back trigger frees its row when put, and pending
//! records that name the same departed object share one row by reference
//! count, so the sizing wipe (01's ledger, `trigger_wipe4`)
//! needs one row per departed object, not one per pending record.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, SHIELD_WORDS, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, delayed_add,
    delayed_to_bytes, maker, pend, pending_to_bytes, shield_add, shield_flag, shield_lki,
    shield_spent, shield_to_words, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p)
}

fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for i in 0..8u32 {
        let ev = Event::zone_move(
            0,
            i,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(100 + i);
        em(&mut g, &mut d, ev, &[]).unwrap();
    }
    (g, d)
}

fn taken(w: &[u32]) -> usize {
    (0..32 * w.len())
        .filter(|&i| w[i / 32] & (1 << (i % 32)) == 0)
        .count()
}

/// A pending record with `images` LKI images; image `k` is filled with `tag[k]`.
fn payload(source: u32, subject: u32, tags: &[u16], out: &mut [u16]) -> usize {
    let p = Pending {
        source,
        subject,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), out));
    for (k, tag) in tags.iter().enumerate() {
        let at = TRIG_RECORD_WORDS + k * TRIG_LKI_WORDS;
        out[at..at + TRIG_LKI_WORDS].fill(*tag);
    }
    TRIG_RECORD_WORDS + tags.len() * TRIG_LKI_WORDS
}

fn pend_ev(cause: u8) -> Event {
    Event::new(K::TriggerPend, 1).with_a(0).with_cause(cause)
}

fn put(row: u32) -> Event {
    Event::new(K::TriggerPut, 1)
        .with_c(row)
        .with_cause(trig_put::PUT)
}

/// (CR 603.10a, D17): "when this dies" pends with the
/// subject's row serving as the source's too; putting it frees that row.
/// Before the fix the row kept one holder forever and the 96-row table
/// stalled after 96 such triggers.
#[test]
fn a_self_trigger_frees_its_lki_row_when_put() {
    let (mut g, mut d) = game();
    let lki0 = taken(&g.lki_free);
    let mut w = [0u16; 128];
    let n = payload(7, 7, &[9], &mut w);
    let ev = pend_ev(pend::SUBJECT_LKI | pend::SOURCE_IS_SUBJECT);
    for _ in 0..2 * g.lki.len() {
        let armed = gx_alloc::check::arm();
        em(&mut g, &mut d, ev, &w[..n]).expect("a free LKI row");
        let row = g.pending[0];
        assert_eq!(row.subject_lki, row.source_lki);
        em(&mut g, &mut d, put(0), &[]).unwrap();
        assert_eq!(armed.disarm(), 0);
        assert_eq!(taken(&g.lki_free), lki0, "the row is freed");
    }
}

/// D17: two pending records naming the same departed object share its row
/// (two holders); the first put keeps it, the second frees it.
#[test]
fn records_naming_one_departed_object_share_a_row() {
    let (mut g, mut d) = game();
    let lki0 = taken(&g.lki_free);
    let mut w = [0u16; 128];
    let n = payload(5, 6, &[9], &mut w);
    em(&mut g, &mut d, pend_ev(pend::SUBJECT_LKI), &w[..n]).unwrap();
    em(&mut g, &mut d, pend_ev(pend::SUBJECT_LKI), &w[..n]).unwrap();
    assert_eq!(taken(&g.lki_free), lki0 + 1);
    let r = g.pending[0].subject_lki;
    assert_eq!(g.pending[1].subject_lki, r);
    assert_eq!(g.lki[r as usize].refs, 2);
    em(&mut g, &mut d, put(0), &[]).unwrap();
    assert_eq!(taken(&g.lki_free), lki0 + 1);
    assert_eq!(g.lki[r as usize].refs, 1);
    em(&mut g, &mut d, put(1), &[]).unwrap();
    assert_eq!(taken(&g.lki_free), lki0);
}

/// D17: a different image never shares; a source image equal to another
/// record's subject image does.
#[test]
fn only_equal_images_share() {
    let (mut g, mut d) = game();
    let lki0 = taken(&g.lki_free);
    let mut w = [0u16; 128];
    let both = pend::SUBJECT_LKI | pend::SOURCE_LKI;
    let n = payload(5, 6, &[9, 8], &mut w);
    em(&mut g, &mut d, pend_ev(both), &w[..n]).unwrap();
    assert_eq!(taken(&g.lki_free), lki0 + 2);
    // Subject 8 is the first record's source image; source 7 is new.
    let n = payload(6, 5, &[8, 7], &mut w);
    em(&mut g, &mut d, pend_ev(both), &w[..n]).unwrap();
    assert_eq!(taken(&g.lki_free), lki0 + 3);
    assert_eq!(g.pending[1].subject_lki, g.pending[0].source_lki);
    assert_ne!(g.pending[1].source_lki, g.pending[0].subject_lki);
    for row in 0..2 {
        em(&mut g, &mut d, put(row), &[]).unwrap();
    }
    assert_eq!(taken(&g.lki_free), lki0);
}

/// The sizing case (01's ledger, bench `trigger_wipe4`): 40 departures, four
/// watchers a seat, each watcher seeing the nine others of its seat leave:
/// 144 pending records with a subject and a source image each (288
/// references) over 40 distinct images. They fit the 96 rows.
#[test]
fn the_sizing_wipe_fits_the_lki_rows() {
    let (mut g, mut d) = game();
    let mut w = [0u16; 128];
    let lki0 = taken(&g.lki_free);
    let both = pend::SUBJECT_LKI | pend::SOURCE_LKI;
    let mut pends = 0;
    for seat in 0..4u16 {
        for watcher in 0..4u16 {
            for other in (0..10u16).filter(|&o| o != watcher) {
                let (src, sub) = (seat * 10 + watcher + 1, seat * 10 + other + 1);
                let n = payload(u32::from(src), u32::from(sub), &[sub, src], &mut w);
                let armed = gx_alloc::check::arm();
                em(&mut g, &mut d, pend_ev(both), &w[..n]).expect("fits");
                assert_eq!(armed.disarm(), 0);
                pends += 1;
            }
        }
    }
    assert_eq!(pends, 144);
    assert_eq!(taken(&g.lki_free), lki0 + 40);
    for row in 0..pends {
        em(&mut g, &mut d, put(row), &[]).unwrap();
    }
    assert_eq!(taken(&g.lki_free), lki0);
}

/// (CR 603.7, D17): a delayed record naming an LKI row holds a
/// reference to it. Putting the pending trigger that took the row keeps it
/// for the delayed record; the record's `DelayedEnd` frees it. Before the fix
/// `DelayedAdd` took no reference, so the put freed the row the record still
/// named and `DelayedEnd` released a free row.
#[test]
fn a_delayed_record_holds_its_named_lki_row() {
    let (mut g, mut d) = game();
    let lki0 = taken(&g.lki_free);
    let mut w = [0u16; 128];
    let n = payload(5, 6, &[9], &mut w);
    em(&mut g, &mut d, pend_ev(pend::SUBJECT_LKI), &w[..n]).unwrap();
    let r = g.pending[0].subject_lki;
    let rec = Delayed {
        source: 5,
        named_lki: r,
        ..Delayed::ZERO
    };
    let mut dw = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&delayed_to_bytes(&rec), &mut dw));
    let armed = gx_alloc::check::arm();
    em(&mut g, &mut d, Event::new(K::DelayedAdd, 1), &dw).unwrap();
    assert_eq!(g.lki[r as usize].refs, 2, "the delayed record's reference");
    em(&mut g, &mut d, put(0), &[]).unwrap();
    assert_eq!(taken(&g.lki_free), lki0 + 1, "the row outlives the put");
    assert_eq!(g.lki[r as usize].refs, 1);
    em(&mut g, &mut d, Event::new(K::DelayedEnd, 1).with_c(0), &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(taken(&g.lki_free), lki0, "DelayedEnd frees it");
    // A record naming a free row is refused, changing nothing.
    let before = *g;
    let e = em(&mut g, &mut d, Event::new(K::DelayedAdd, 1), &dw);
    assert!(e.is_err());
    assert!(*g == before);
}

/// (CR 603.7d, 608.2h; `delayed_add::SOURCE`): each waiting record of a source that leaves takes one
/// reference to the source's one row, a record that names a row already is left alone, `DelayedEnd` gives
/// the reference back whether or not the ability fired, and an undo while they wait restores all of it.
#[test]
fn a_delayed_record_holds_its_source_as_it_left() {
    let (mut g, mut d) = game();
    let lki0 = taken(&g.lki_free);
    let rec = Delayed {
        source: 5,
        named_lki: NO_LKI,
        ..Delayed::ZERO
    };
    let mut dw = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&delayed_to_bytes(&rec), &mut dw));
    for _ in 0..3 {
        em(&mut g, &mut d, Event::new(K::DelayedAdd, 1), &dw).unwrap();
    }
    let image = |tag: u16| {
        let mut w = [tag; TRIG_LKI_WORDS];
        w[..2].copy_from_slice(&[5, 0]);
        w
    };
    let keep = |row: u32| {
        Event::new(K::DelayedAdd, 2)
            .with_cause(delayed_add::SOURCE)
            .with_c(row)
    };
    let before = *g;
    let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    for row in 0..2 {
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &keep(row), &image(9)).unwrap();
    }
    assert_eq!(taken(&g.lki_free), lki0 + 1, "one row for one departure");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
    assert_eq!(g.delayed, before.delayed);
    assert_eq!(g.lki, before.lki);
    assert_eq!(g.lki_free, before.lki_free);

    for row in 0..2 {
        em(&mut g, &mut d, keep(row), &image(9)).unwrap();
    }
    let r = g.delayed[0].named_lki;
    assert_eq!((g.delayed[1].named_lki, g.delayed[2].named_lki), (r, NO_LKI));
    assert_eq!(g.lki[usize::from(r)].refs, 2);
    // The record has its row: a second image changes nothing.
    em(&mut g, &mut d, keep(0), &image(7)).unwrap();
    assert_eq!((g.delayed[0].named_lki, taken(&g.lki_free)), (r, lki0 + 1));
    for row in 0..3 {
        em(&mut g, &mut d, Event::new(K::DelayedEnd, 3).with_c(row), &[]).unwrap();
    }
    assert_eq!(taken(&g.lki_free), lki0, "the last record frees it");
    // No such record: refused.
    assert!(em(&mut g, &mut d, keep(0), &image(9)).is_err());
}

/// (CR 608.2h, 615.5; `shield_add::SOURCE`): the rows that an object made take one reference each to its one
/// last-known row as it leaves, and still say who made them. One that is used up stands for its text until it is
/// ended; a new one may begin with the row. Undo restores all of it, and the last end frees the row.
#[test]
fn a_made_shield_holds_its_maker_as_it_left() {
    const BY: u32 = 0x1_0005;
    let (mut g, mut d) = game();
    let lki0 = taken(&g.lki_free);
    let made = |source: u32| {
        let sh = Shield {
            recipient: 1,
            source,
            remaining: 3,
            flags: shield_flag::BODY,
            ..Shield::ZERO
        };
        let mut w = [0u16; SHIELD_WORDS];
        assert!(shield_to_words(&sh, &mut w));
        w
    };
    let add = |row: u32| Event::new(K::ShieldAdd, 1).with_c(row);
    let of = |row: u32, kind: K| Event::new(kind, 3).with_c(row);
    let mut image = [9u16; TRIG_LKI_WORDS];
    image[..2].copy_from_slice(&[5, 1]);
    for row in 0..2 {
        em(&mut g, &mut d, add(row), &made(BY)).unwrap();
    }
    let keep = |row: u32| add(row).with_cause(shield_add::SOURCE);
    let before = *g;
    let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    for (ev, w) in [
        (keep(0), &image[..]),
        (keep(1), &image[..]),
        (of(0, K::ShieldUse).with_b(3), &[][..]),
        (of(0, K::ShieldEnd), &[][..]),
        (of(1, K::ShieldEnd), &[][..]),
    ] {
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, w).unwrap();
    }
    assert_eq!(taken(&g.lki_free), lki0);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
    assert_eq!((&g.shields, g.shields_free), (&before.shields, before.shields_free));
    assert_eq!((&g.lki, g.lki_free), (&before.lki, before.lki_free));

    for row in 0..2 {
        em(&mut g, &mut d, keep(row), &image).unwrap();
    }
    let r = shield_lki(&g.shields[0]);
    assert_eq!((shield_lki(&g.shields[1]), maker(&g.lki, &g.shields[0])), (r, BY));
    // A third begins with the row, as one made by an ability whose source had left does.
    em(&mut g, &mut d, add(2), &made(u32::from(r) + 1)).unwrap();
    assert_eq!((g.lki[usize::from(r)].refs, taken(&g.lki_free)), (3, lki0 + 1));
    em(&mut g, &mut d, of(0, K::ShieldUse).with_b(3), &[]).unwrap();
    assert!(shield_spent(&g.shields[0]) && !shield_spent(&g.shields[1]));
    assert_eq!(maker(&g.lki, &g.shields[0]), BY, "it stands for its text");
    for row in 0..3 {
        em(&mut g, &mut d, of(row, K::ShieldEnd), &[]).unwrap();
    }
    assert_eq!(taken(&g.lki_free), lki0, "the last end frees it");
    // No such row, and a free last-known row: refused.
    assert!(em(&mut g, &mut d, keep(0), &image).is_err());
    assert!(em(&mut g, &mut d, add(0), &made(u32::from(r) + 1)).is_err());
}
