//! Finding 5 (#1042): event groups store the exact LKI row index per departed
//! member (`ObjRef { slot: row, incarnation: 0 }`) in `store.targets`, so
//! release and copy always act on that exact row even when two live LKI rows
//! share the same `old` (e.g. at the 254-ref ceiling) or a mixed group mixes
//! departed and live members.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, pend, pending_to_bytes, trig_put,
};
use gx_state::event::{Event, EventKind as K, emit, stack_word};
use gx_state::journal::NoJournal;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn lki_bytes(old: u32, tag: u8) -> [u8; Lki::SIZE] {
    let mut b = [0u8; Lki::SIZE];
    b[0..4].copy_from_slice(&old.to_le_bytes());
    b[8] = tag;
    b
}

fn group_payload(members: &[(u32, Option<[u8; Lki::SIZE]>)], out: &mut [u16]) -> usize {
    let p = Pending {
        source: members[0].0,
        subject: members[0].0,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), out));
    let mut at = TRIG_RECORD_WORDS;
    out[at] = members.len() as u16;
    at += 1;
    for &(m, _) in members {
        out[at] = m as u16;
        out[at + 1] = (m >> 16) as u16;
        at += 2;
    }
    for (_, img) in members {
        let b = img.unwrap_or([0u8; Lki::SIZE]);
        assert!(bytes_to_words(&b, &mut out[at..]));
        at += TRIG_LKI_WORDS;
    }
    at
}

/// When row 0 already holds `old` at the refs ceiling (254), a grouped trigger
/// allocates row 1 and stores `ObjRef { slot: 1, incarnation: 0 }` in
/// `store.targets`. Dropping the group frees row 1 and leaves row 0 at 254.
#[test]
fn group_release_uses_stored_lki_row_when_duplicate_old_exists() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let old = ObjRef {
        slot: 5,
        incarnation: 1,
    }
    .to_u32();
    let img = lki_bytes(old, 7);

    // Seed row 0 at the refs ceiling (254).
    g.lki[0].old = old;
    g.lki[0].refs = u8::MAX - 1;
    g.lki[0].chars_copy[0] = 7;
    g.lki_free[0] &= !1u32;

    let mut w = [0u16; 256];
    let n = group_payload(&[(old, Some(img))], &mut w);
    let ev = Event::new(K::TriggerPend, 1).with_cause(pend::GROUP | pend::GROUP_LKI);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &ev, &w[..n]).expect("pend group");

    // Row 1 was allocated and its exact index stored in targets with incarnation 0.
    assert!(!zone::bit(&g.lki_free, 1));
    assert_eq!(g.lki[1].refs, 1);
    let (first, count) = stack_word::run(g.pending[0].group_at).expect("group run");
    assert_eq!(count, 1);
    assert_eq!(
        g.targets[first],
        ObjRef {
            slot: 1,
            incarnation: 0
        }
    );

    // Dropping the pending trigger frees row 1 and NEVER touches row 0!
    let drop_ev = Event::new(K::TriggerPut, 2)
        .with_cause(trig_put::DROP)
        .with_a(0);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &drop_ev, &[]).expect("drop group");
    assert!(zone::bit(&g.lki_free, 1), "row 1 must be freed");
    assert!(!zone::bit(&g.lki_free, 0), "row 0 must stay live");
    assert_eq!(g.lki[0].refs, u8::MAX - 1, "row 0 refs untouched");
}

/// In a mixed group `{departed A, live B}`, live B keeps its `incarnation != 0`
/// ObjRef and holds no LKI row; if B later dies and gets an LKI row of its own,
/// dropping the first group frees only A's row and leaves B's LKI row intact.
#[test]
fn mixed_group_never_releases_later_lki_row_of_live_member() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let create = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(10);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &create, &[]).unwrap();
    let live_b = ObjRef {
        slot: 0,
        incarnation: g.slots[0].incarnation,
    }
    .to_u32();
    let dep_a = ObjRef {
        slot: 5,
        incarnation: 1,
    }
    .to_u32();

    let mut w = [0u16; 256];
    let n = group_payload(
        &[(dep_a, Some(lki_bytes(dep_a, 1))), (live_b, None)],
        &mut w,
    );
    let ev = Event::new(K::TriggerPend, 1).with_cause(pend::GROUP | pend::GROUP_LKI);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &ev, &w[..n]).expect("pend mixed");

    // Only A took an LKI row (row 0); live_b is stored as a live ObjRef.
    assert!(!zone::bit(&g.lki_free, 0));
    assert!(zone::bit(&g.lki_free, 1));
    let (first, count) = stack_word::run(g.pending[0].group_at).unwrap();
    assert_eq!(count, 2);
    assert_eq!(
        g.targets[first],
        ObjRef {
            slot: 0,
            incarnation: 0
        }
    );
    assert_eq!(g.targets[first + 1], ObjRef::from_u32(live_b));

    // Later, B dies and gets its own LKI row (row 1, refs = 1).
    g.lki[1].old = live_b;
    g.lki[1].refs = 1;
    g.lki_free[0] &= !(1u32 << 1);

    // Dropping the mixed group frees row 0 (A) and leaves row 1 (B) untouched!
    let drop_ev = Event::new(K::TriggerPut, 2)
        .with_cause(trig_put::DROP)
        .with_a(0);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &drop_ev, &[]).expect("drop mixed");
    assert!(zone::bit(&g.lki_free, 0), "A's LKI row freed");
    assert!(!zone::bit(&g.lki_free, 1), "B's later LKI row stays live");
    assert_eq!(g.lki[1].refs, 1, "B's later LKI refs untouched");
}
