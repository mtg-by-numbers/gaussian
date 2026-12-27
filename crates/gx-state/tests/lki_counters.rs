//! The counters a departing source had, kept in the LKI spill pool (CR 122.2,
//! 400.7, 608.2h; D17, owner A23): a `COUNTERS` entry holds three counter
//! cells in the slot's own `kind 8 | n 24` form, more kinds chain, the entry
//! is written only for an object that had counters, and the `Lki` record does
//! not grow. A full pool stalls the record and changes nothing.
//!
//! Design: docs/hld/layouts/06-lki-spill.toml.

gx_alloc::install!();

use gx_state::event::emit::{
    TRIG_LKI_WORDS, bytes_to_words, chain_head, lki_row_counter, lki_row_facts, lki_to_bytes,
};
use gx_state::event::push_ability::ACTIVATED_FLAG;
use gx_state::event::{EmitError, Event, EventKind as K, emit, next_batch, open_mark, rollback};
use gx_state::facts::{self as reg, lki_spill_kind, to_words};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Pos};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p)
}

fn free_slot(g: &St) -> u16 {
    g.slots
        .iter()
        .position(|s| s.zone == zone::NONE)
        .expect("a free slot")
        .try_into()
        .expect("a slot index")
}

/// A battlefield object holding `kinds` as `(counter id, count)`.
fn permanent(g: &mut St, d: &mut Dv, card: u16, kinds: &[(u32, u32)]) -> ObjRef {
    let slot = free_slot(g);
    let o = g
        .create(slot, card, 0, 0, zone::battlefield(n4::N), Pos::Bottom)
        .expect("a new permanent");
    for &(id, n) in kinds {
        let ev = Event::new(K::AddCounters, 1)
            .with_a(o.to_u32())
            .with_c(id | n << 8);
        em(g, d, ev, &[]).expect("counters go on");
    }
    o
}

fn image(src: ObjRef) -> [u16; TRIG_LKI_WORDS] {
    let rec = Lki {
        old: src.to_u32(),
        from: zone::battlefield(n4::N),
        to: zone::graveyard(0),
        ..Lki::ZERO
    };
    let mut w = [0u16; TRIG_LKI_WORDS];
    assert!(bytes_to_words(&lki_to_bytes(&rec), &mut w));
    w
}

/// An activated ability of `src` takes the source's departure image, with a
/// facts word when `facts` is given. Returns the row.
fn depart(g: &mut St, d: &mut Dv, src: ObjRef, facts: Option<u64>) -> Result<usize, EmitError> {
    let batch = next_batch(g)?;
    let pushed = em(
        g,
        d,
        Event::new(K::PushAbility, batch)
            .with_seat(0)
            .with_a(u32::from(free_slot(g)))
            .with_b(src.to_u32())
            .with_c(1)
            .with_flags(ACTIVATED_FLAG),
        &[],
    )?;
    let mut p = [0u16; TRIG_LKI_WORDS + reg::WORDS];
    p[..TRIG_LKI_WORDS].copy_from_slice(&image(src));
    let mut cause = 0u8;
    if let Some(w) = facts {
        p[TRIG_LKI_WORDS..].copy_from_slice(&to_words(w));
        cause = 1;
    }
    let batch = next_batch(g)?;
    let ev = Event::new(K::SourceLki, batch)
        .with_a(0)
        .with_b(pushed.to_u32())
        .with_cause(cause);
    em(g, d, ev, &p)?;
    let flags = g.slots[usize::from(pushed.slot)].cast_flags;
    Ok(usize::from(flags & gx_state::event::push_ability::LKI_MASK) - 1)
}

fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    (g, Box::new(Dv::ZERO))
}

fn entries(g: &St, kind: u8) -> usize {
    g.lki_spill
        .iter()
        .filter(|e| e.kind == kind && e.count != 0)
        .count()
}

/// CR 608.2h: the departed source's count of each kind reads back, and a kind
/// it never had reads 0. Four kinds fill the three inline cells and one spill
/// cell, so two chained entries hold them.
#[test]
fn a_departed_source_keeps_its_counts_across_chained_entries() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, &mut d, 101, &[(12, 3), (3, 5), (1, 2), (40, 7)]);
    let row = depart(&mut g, &mut d, src, None).expect("the row");
    assert_eq!(g.lki_spill_pool.used, 2, "four cells take two entries");
    assert_eq!(entries(&g, lki_spill_kind::COUNTERS), 2);
    for (id, n) in [(12, 3), (3, 5), (1, 2), (40, 7), (9, 0)] {
        assert_eq!(
            lki_row_counter(&g.lki[row], &g.lki_spill, id),
            n,
            "kind {id}"
        );
    }
    // Leaving the zone clears the slot (CR 122.2), the row still has the counts.
    let dest = zone::pack_dest(zone::graveyard(0), Pos::Bottom);
    let batch = next_batch(&mut *g).unwrap();
    let mv = Event::zone_move(batch, 0, dest, zone::Cause::Destroy).with_a(src.to_u32());
    let _ = em(&mut g, &mut d, mv, &[]);
    assert_eq!(lki_row_counter(&g.lki[row], &g.lki_spill, 12), 3);
}

/// The entry is written only for an object that had counters, and holders of
/// one departure share one set of entries.
#[test]
fn no_counters_take_no_entry_and_holders_share() {
    let (mut g, mut d) = game();
    let bare = permanent(&mut g, &mut d, 101, &[]);
    depart(&mut g, &mut d, bare, None).expect("the row");
    assert_eq!(g.lki_spill_pool.used, 0, "no counters, no entry");

    let src = permanent(&mut g, &mut d, 102, &[(12, 3)]);
    let a = depart(&mut g, &mut d, src, None).expect("first holder");
    let b = depart(&mut g, &mut d, src, None).expect("second holder");
    assert_eq!(a, b, "one row");
    assert_eq!(g.lki_spill_pool.used, 1, "one entry for both holders");
    assert_eq!(std::mem::size_of::<Lki>(), 72);
}

/// The facts word stays the head of the chain, with the counters after it.
#[test]
fn counters_chain_after_the_facts_word() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, &mut d, 101, &[(12, 3)]);
    let word = 1u64 << 8 | 2 << 24;
    let row = depart(&mut g, &mut d, src, Some(word)).expect("the row");
    assert_eq!(g.lki_spill_pool.used, 2);
    assert_eq!(lki_row_facts(&g.lki[row], &g.lki_spill), Some(word));
    assert_eq!(lki_row_counter(&g.lki[row], &g.lki_spill, 12), 3);
    let head = usize::from(chain_head(&g.lki[row]));
    assert_eq!(g.lki_spill[head].kind, lki_spill_kind::FACTS);
}

/// Release frees every entry of the chain, and a rollback is byte-exact.
#[test]
fn release_frees_the_chain_and_rollback_is_exact() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, &mut d, 101, &[(12, 3), (3, 5), (1, 2), (40, 7)]);
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let batch = next_batch(&mut *g).unwrap();
    let slot = free_slot(&g);
    let pushed = em(
        &mut g,
        &mut d,
        Event::new(K::PushAbility, batch)
            .with_seat(0)
            .with_a(u32::from(slot))
            .with_b(src.to_u32())
            .with_c(1)
            .with_flags(ACTIVATED_FLAG),
        &[],
    )
    .unwrap();
    let batch = next_batch(&mut *g).unwrap();
    em(
        &mut g,
        &mut d,
        Event::new(K::SourceLki, batch)
            .with_a(0)
            .with_b(pushed.to_u32()),
        &image(src),
    )
    .unwrap();
    assert_eq!(g.lki_spill_pool.used, 2);
    let batch = next_batch(&mut *g).unwrap();
    let pop = Event::new(K::PopStack, batch)
        .with_a(pushed.to_u32())
        .with_cause(zone::Cause::Resolve as u8);
    em(&mut g, &mut d, pop, &[]).unwrap();
    assert_eq!(g.lki_spill_pool.used, 0, "the whole chain is free again");
    assert_eq!(g.lki_spill_pool.high, 2);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "rollback of the run is byte-equal");
}

/// A full pool is a capacity stall that changes nothing (the same outcome as
/// a facts word with no entry left): the departure is never recorded with a
/// wrong count.
#[test]
fn a_full_pool_stalls_the_departure() {
    let (mut g, mut d) = game();
    let src = permanent(&mut g, &mut d, 101, &[(12, 3)]);
    // Take every entry: each is a distinct departed object with counters.
    let total = g.lki_spill.len();
    for k in 0..total {
        let o = permanent(&mut g, &mut d, 200 + k as u16, &[(12, 1)]);
        depart(&mut g, &mut d, o, None).unwrap_or_else(|e| panic!("k={k}: {e:?}"));
    }
    assert_eq!(g.lki_spill_pool.used as usize, total);
    assert_eq!(g.lki_spill_pool.free, zone::END, "the free list is empty");
    let e = depart(&mut g, &mut d, src, None);
    assert!(
        matches!(
            e,
            Err(EmitError::Capacity(gx_state::journal::CapacityExceeded {
                what: gx_state::journal::Capacity::Pool,
                ..
            }))
        ),
        "a full pool stalls: {e:?}"
    );
    // The ability was pushed before the stalled record; nothing of the record is kept.
    assert_eq!(g.lki_spill_pool.used as usize, total);
    assert_eq!(g.lki_spill_pool.high as usize, total);
}

/// CR 122.2, 608.2h: any number of kinds leaves with every count, in as many chained entries as
/// it needs. Only the pool is a limit: with fewer entries free than the kinds need, the record is
/// the same stall as a full pool, never a short count, and takes none of the free ones.
#[test]
fn seven_kinds_are_all_kept_or_stall_and_are_never_truncated() {
    let kinds: Vec<(u32, u32)> = (1..=7).map(|k| (k, 10 + k)).collect();
    let (mut g, mut d) = game();
    let src = permanent(&mut g, &mut d, 101, &kinds);
    let row = depart(&mut g, &mut d, src, None).expect("the row");
    assert_eq!(g.lki_spill_pool.used, 3, "seven cells take three entries");
    for &(id, n) in &kinds {
        let got = lki_row_counter(&g.lki[row], &g.lki_spill, id as u8);
        assert_eq!(got, n, "kind {id}");
    }
    assert_eq!(lki_row_counter(&g.lki[row], &g.lki_spill, 8), 0);

    // One entry short: two are free, three are needed.
    let (mut g, mut d) = game();
    let src = permanent(&mut g, &mut d, 101, &kinds);
    let taken = g.lki_spill.len() - 2;
    for k in 0..taken {
        let o = permanent(&mut g, &mut d, 200 + k as u16, &[(12, 1)]);
        depart(&mut g, &mut d, o, None).unwrap_or_else(|e| panic!("k={k}: {e:?}"));
    }
    let e = depart(&mut g, &mut d, src, None);
    assert!(
        matches!(
            e,
            Err(EmitError::Capacity(gx_state::journal::CapacityExceeded {
                what: gx_state::journal::Capacity::Pool,
                ..
            }))
        ),
        "two free entries of three: {e:?}"
    );
    assert_eq!(g.lki_spill_pool.used as usize, taken, "nothing is kept");
    assert_eq!(entries(&g, lki_spill_kind::COUNTERS), taken);
}

/// Worst-case pool use of a full-board wipe at four seats, measured: a batch
/// stages at most 24 stack-ability rows (`MAX_SNAPS`), each source a distinct
/// departure. With three kinds a source takes one entry (24 of the pool's 80);
/// with six, as many as the counter pool holds for 24 permanents, two (48 of 80).
#[test]
fn a_wipe_of_countered_sources_stays_inside_the_pool() {
    for (kinds, entries) in [(3u32, 24u16), (6, 48)] {
        let (mut g, mut d) = game();
        assert_eq!(g.lki_spill.len(), 80, "S/8 entries at four seats");
        for k in 0..24 {
            let counters: Vec<(u32, u32)> = (1..=kinds).map(|i| (i, 1 + k)).collect();
            let src = permanent(&mut g, &mut d, 300 + k as u16, &counters);
            depart(&mut g, &mut d, src, None).expect("a row");
        }
        assert_eq!(g.lki_spill_pool.used, entries, "{kinds} kinds");
        assert_eq!(g.lki_spill_pool.high, entries, "{kinds} kinds");
    }
}
