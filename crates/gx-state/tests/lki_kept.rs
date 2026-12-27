//! The counters of an object whose own leaving made the trigger (CR 122.2, 122.8, 603.10a):
//! a `TriggerPend` row carries them behind its other words, and the fold keeps them on the
//! object's last-known row, once for all its holders. One kind takes the spare words of the
//! row's facts entry, so an object with one kind costs one entry of the spill pool. Any number of
//! kinds is kept while the pool has entries; a full pool is the capacity stall, and nothing of the
//! row is written.
//!
//! Design: docs/hld/layouts/06-lki-spill.toml.

gx_alloc::install!();

use gx_state::event::emit::{
    KeptCells, NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words,
    lki_row_attacked, lki_row_cells, lki_row_counter, lki_row_facts, lki_to_bytes, pend,
    pending_to_bytes, staged_len, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::facts::{WORDS, to_words};
use gx_state::journal::{Capacity, CapacityExceeded, Undo};
use gx_state::store::d01_store_identity_zones::{CounterCell, Lki, Slot};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;

type St = n4::Store;
type Dv = n4::Derived;

const FACTS: u64 = 1 << 8 | 3 << 24;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<Undo, (), St>(g, d, &mut (), &ev, p)
}

fn game() -> (Box<St>, Box<Dv>) {
    (Box::new(St::EMPTY), Box::new(Dv::ZERO))
}

fn gone(k: u32) -> u32 {
    let o = ObjRef {
        slot: k as u16,
        incarnation: 1,
    };
    o.to_u32()
}

fn image(old: u32) -> [u16; TRIG_LKI_WORDS] {
    let rec = Lki {
        old,
        from: zone::battlefield(4),
        to: zone::graveyard(0),
        ..Lki::ZERO
    };
    let mut w = [0u16; TRIG_LKI_WORDS];
    assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
    w
}

/// The cells of `n` kinds, kind `k` with `10 * k` counters.
fn cells(n: usize) -> Vec<u32> {
    (1..=n as u32).map(|k| k | (10 * k) << 8).collect()
}

/// The entry of `obj` with [`cells`] of `n` kinds, from a slot with three of them inline.
fn kept(obj: u32, n: usize, attacks: bool) -> Vec<u16> {
    let all = cells(n);
    let at = |i: usize| all.get(i).copied().unwrap_or(0);
    let chain = all.get(3..).unwrap_or(&[]);
    let pool: Vec<_> = (1u16..)
        .zip(chain)
        .map(|(i, &cell)| CounterCell {
            cell,
            next: if usize::from(i) == chain.len() { zone::END } else { i },
            ..CounterCell::ZERO
        })
        .collect();
    let slot = Slot {
        counters_0: at(0),
        counters_1: at(1),
        counters_2: at(2),
        spill: if chain.is_empty() { zone::END } else { 0 },
        status: if attacks { zone::status::ATTACKING } else { 0 },
        ..Slot::ZERO
    };
    let mut w = vec![0; 3 + 2 * n];
    assert_eq!(KeptCells::put(obj, &slot, &pool, &mut w), Some(w.len()));
    let short = &mut vec![0; w.len() - 1];
    assert_eq!(KeptCells::put(obj, &slot, &pool, short), None);
    w
}

fn record(obj: u32) -> Vec<u16> {
    let p = Pending {
        source: obj,
        subject: obj,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut w = vec![0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    w
}

fn with_tail(ev: Event, w: &mut Vec<u16>, tail: &[Vec<u16>]) -> Event {
    let at = w.len();
    tail.iter().for_each(|k| w.extend_from_slice(k));
    let ev = ev.with_c((w.len() - at) as u32);
    assert_eq!(staged_len(K::TriggerPend, &ev, w, 0), Some(w.len()));
    ev
}

/// The trigger that `obj`'s own leaving makes.
fn own(obj: u32, facts: u64, tail: &[Vec<u16>]) -> (Event, Vec<u16>) {
    let mut w = record(obj);
    w.extend_from_slice(&image(obj));
    let mut cause = pend::SUBJECT_LKI | pend::SOURCE_IS_SUBJECT;
    if facts != 0 {
        cause |= pend::SUBJECT_FACTS;
        w.extend_from_slice(&to_words(facts)[..WORDS]);
    }
    let ev = Event::new(K::TriggerPend, 1).with_cause(cause);
    let ev = with_tail(ev, &mut w, tail);
    (ev, w)
}

/// One trigger about all of `objs`, which left together.
fn group(objs: &[u32], tail: &[Vec<u16>]) -> (Event, Vec<u16>) {
    let mut w = record(objs[0]);
    w.push(objs.len() as u16);
    for o in objs {
        w.extend_from_slice(&[*o as u16, (o >> 16) as u16]);
    }
    for o in objs {
        w.extend_from_slice(&image(*o));
    }
    let ev = Event::new(K::TriggerPend, 1).with_cause(pend::GROUP | pend::GROUP_LKI);
    let ev = with_tail(ev, &mut w, tail);
    (ev, w)
}

fn row_of(g: &St, obj: u32) -> Lki {
    *g.lki
        .iter()
        .find(|l| l.old == obj && l.refs != 0)
        .expect("a row")
}

fn check(g: &St, obj: u32, n: usize) {
    let l = row_of(g, obj);
    let mut held: Vec<_> = lki_row_cells(&l, &g.lki_spill).collect();
    held.sort_unstable_by_key(|c| c & 0xff);
    assert_eq!(held, cells(n));
    let mut total = 0;
    for kind in 1..=n as u32 + 1 {
        let want = if kind <= n as u32 { 10 * kind } else { 0 };
        assert_eq!(lki_row_counter(&l, &g.lki_spill, kind as u8), want);
        total += want;
    }
    assert_eq!(lki_row_counter(&l, &g.lki_spill, 0), total, "every kind");
}

fn stalls(r: Result<ObjRef, EmitError>) {
    let pool = matches!(
        r,
        Err(EmitError::Capacity(CapacityExceeded {
            what: Capacity::Pool,
            ..
        }))
    );
    assert!(pool, "the pool stall: {r:?}");
}

/// Every number of kinds, with and without a facts word, for an attacker and another: the
/// counts read back, the facts word is untouched, the entries are the fewest there can be, the
/// last release frees them, and undo is exact.
#[test]
fn each_number_of_kinds_reads_back_and_undoes() {
    for facts in [0, FACTS] {
        for attacks in [false, true] {
            for n in (1..=12).chain([110, 230]) {
                let (mut g, mut d) = game();
                let snap = *g;
                let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
                let (ev, w) = own(gone(5), facts, &[kept(gone(5), n, attacks)]);
                em(&mut g, &mut d, ev, &w).unwrap();
                check(&g, gone(5), n);
                let l = row_of(&g, gone(5));
                assert_eq!(
                    lki_row_facts(&l, &g.lki_spill),
                    (facts != 0).then_some(facts)
                );
                assert_eq!(lki_row_attacked(&l, &g.lki_spill), None, "no attack target");
                let packed = usize::from(facts != 0 && !attacks);
                let want = usize::from(facts != 0) + (n - packed).div_ceil(3);
                assert_eq!(usize::from(g.lki_spill_pool.used), want, "{n} kinds");
                let put = Event::new(K::TriggerPut, 1).with_cause(trig_put::DROP);
                em(&mut g, &mut d, put, &[]).unwrap();
                assert_eq!(g.lki_spill_pool.used, 0, "all entries are free again");
                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
                assert!(*g == snap, "undo is byte-exact");
            }
        }
    }
}

/// Two abilities of one leaving object share one row and its counters are there once; a row
/// that a trigger without them made gets them from the next, and undo takes them off again.
#[test]
fn holders_of_one_leaving_share_the_counters() {
    for (facts, n) in [(0, 1), (0, 4), (0, 9), (FACTS, 1), (FACTS, 5), (FACTS, 8)] {
        let (mut g, mut d) = game();
        let obj = gone(5);
        let (ev, w) = own(obj, facts, &[]);
        em(&mut g, &mut d, ev, &w).unwrap();
        check(&g, obj, 0);
        let snap = *g;
        let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        let (ev, w) = own(obj, facts, &[kept(obj, n, false)]);
        em(&mut g, &mut d, ev, &w).unwrap();
        check(&g, obj, n);
        let used = g.lki_spill_pool.used;
        em(&mut g, &mut d, ev, &w).unwrap();
        check(&g, obj, n);
        assert_eq!(g.lki_spill_pool.used, used, "once for all holders");
        assert_eq!(g.lki.iter().filter(|l| l.old == obj).count(), 1);
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "undo is byte-exact");
    }
}

/// A trigger about several objects that left together keeps the counters of each; one without
/// counters has none.
#[test]
fn a_group_keeps_each_members_counters() {
    let (mut g, mut d) = game();
    let objs = [gone(5), gone(6), gone(7)];
    let tail = [kept(objs[0], 2, false), kept(objs[2], 11, true)];
    let (ev, w) = group(&objs, &tail);
    em(&mut g, &mut d, ev, &w).unwrap();
    for (o, n) in objs.into_iter().zip([2, 0, 11]) {
        check(&g, o, n);
    }
}

/// More kinds than the pool has room for, the pool's last entry taken, and the last member of a
/// group as the one that does not fit: the stall, with the store as it was.
#[test]
fn what_does_not_fit_stalls_and_changes_nothing() {
    let (mut g, mut d) = game();
    let objs = [gone(5), gone(6)];
    let many = kept(objs[1], 3 * g.lki_spill.len() + 1, false);
    for (ev, w) in [
        own(objs[1], 0, core::slice::from_ref(&many)),
        own(objs[1], FACTS, core::slice::from_ref(&many)),
        group(&objs, &[kept(objs[0], 1, false), many]),
    ] {
        let snap = *g;
        stalls(em(&mut g, &mut d, ev, &w));
        assert!(*g == snap, "nothing is written");
    }
    // All but one entry: an object of six kinds takes two.
    let total = g.lki_spill.len();
    let fill = total / 2 - 1;
    for k in 0..fill {
        let o = gone(20 + k as u32);
        let (ev, w) = own(o, 0, &[kept(o, 6, false)]);
        em(&mut g, &mut d, ev, &w).unwrap();
    }
    let o = gone(20 + fill as u32);
    let (ev, w) = own(o, 0, &[kept(o, 1, false)]);
    em(&mut g, &mut d, ev, &w).unwrap();
    assert_eq!(usize::from(g.lki_spill_pool.used), total - 1);
    for (ev, w) in [
        own(objs[1], 0, &[kept(objs[1], 4, false)]),
        own(objs[1], FACTS, &[kept(objs[1], 2, false)]),
        group(&objs, &[kept(objs[0], 1, false), kept(objs[1], 1, false)]),
    ] {
        let snap = *g;
        stalls(em(&mut g, &mut d, ev, &w));
        assert!(*g == snap, "nothing is written");
    }
    // The last entry still holds one object with one kind and a facts word.
    let (ev, w) = own(objs[1], FACTS, &[kept(objs[1], 1, false)]);
    em(&mut g, &mut d, ev, &w).unwrap();
    check(&g, objs[1], 1);
}

/// Words that are no entry are refused, not read past.
#[test]
fn a_tail_that_is_no_entry_is_refused() {
    let (mut g, mut d) = game();
    let (ev, w) = own(gone(5), 0, &[kept(gone(5), 2, false)]);
    let snap = *g;
    let short = ev.with_c(ev.c() - 1);
    let long = ev.with_c(ev.c() + 1);
    for ev in [short, long] {
        let r = em(&mut g, &mut d, ev, &w);
        assert_eq!(r, Err(EmitError::BadOperand(K::TriggerPend)));
        assert!(*g == snap, "nothing is written");
    }
}
