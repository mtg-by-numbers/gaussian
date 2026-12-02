//! D17 (CR 603.10a, 608.2h): grouped `TriggerPend` LKI hold planning must
//! not reclaim a shared row that the same hold plan has already filled to the
//! `u8::MAX - 1` refs ceiling; excess holders spill to a fresh row so no
//! reference saturates and drops return every row to its exact prior count.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, lki_from_bytes, pend,
    pending_to_bytes, trig_put,
};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;

type St = n4::Store;
type Dv = n4::Derived;

fn lki_bytes(old: u32, tag: u8) -> [u8; Lki::SIZE] {
    let mut b = [0u8; Lki::SIZE];
    b[0..4].copy_from_slice(&old.to_le_bytes());
    b[8] = tag;
    b
}

fn group_payload(
    subject_img: Option<&[u8; Lki::SIZE]>,
    source_img: Option<&[u8; Lki::SIZE]>,
    members: &[(u32, Option<[u8; Lki::SIZE]>)],
    out: &mut [u16],
) -> usize {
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
    if let Some(img) = subject_img {
        assert!(bytes_to_words(img, &mut out[at..]));
        at += TRIG_LKI_WORDS;
    }
    if let Some(img) = source_img {
        assert!(bytes_to_words(img, &mut out[at..]));
        at += TRIG_LKI_WORDS;
    }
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

/// With row 0 at `refs = u8::MAX - 2` (253), staging the same image three
/// times (subject, source, member 0) in one grouped `TriggerPend` must bring
/// row 0 to at most `u8::MAX - 1` (254) and spill the remaining two holders
/// to a fresh row; dropping the pending trigger restores row 0 to 253 and
/// frees every spilled row.
#[test]
fn group_hold_spills_past_ceiling_without_reclaiming_row() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let old = ObjRef {
        slot: 5,
        incarnation: 1,
    }
    .to_u32();
    let img = lki_bytes(old, 7);

    // Seed row 0 one ref below the ceiling (253) with exact image `img`.
    let start_refs = u8::MAX - 2;
    g.lki[0] = lki_from_bytes(&img);
    g.lki[0].refs = start_refs;
    g.lki_free[0] &= !1u32;

    let mut w = [0u16; 256];
    let n = group_payload(Some(&img), Some(&img), &[(old, Some(img))], &mut w);
    let ev = Event::new(K::TriggerPend, 1)
        .with_cause(pend::SUBJECT_LKI | pend::SOURCE_LKI | pend::GROUP | pend::GROUP_LKI);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &ev, &w[..n]).expect("pend group");

    let mut total_refs: u32 = 0;
    for (i, row) in g.lki.iter().enumerate() {
        if !zone::bit(&g.lki_free, i) {
            assert!(
                row.refs < u8::MAX,
                "row {i} exceeded ceiling: refs={}",
                row.refs
            );
            if row.old == old {
                total_refs += u32::from(row.refs);
            }
        }
    }
    assert_eq!(
        total_refs,
        u32::from(start_refs) + 3,
        "all 3 new holders must be accounted for alongside the 253 seeded refs"
    );

    let drop_ev = Event::new(K::TriggerPut, 2)
        .with_cause(trig_put::DROP)
        .with_c(0);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &drop_ev, &[]).expect("drop group");

    assert!(!zone::bit(&g.lki_free, 0), "row 0 must stay live");
    assert_eq!(
        g.lki[0].refs, start_refs,
        "row 0 must return to exactly {start_refs}"
    );
    for i in 1..g.lki.len() {
        assert!(
            zone::bit(&g.lki_free, i),
            "spilled row {i} must be freed after drop"
        );
    }
}

/// With row 0 already at the `u8::MAX - 1` (254) ceiling, all three holders
/// of the same image in one grouped `TriggerPend` spill into a single fresh
/// row with `refs == 3`, and dropping frees that row while leaving row 0 at 254.
#[test]
fn group_hold_at_ceiling_spills_all_three_to_one_fresh_row() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let old = ObjRef {
        slot: 5,
        incarnation: 1,
    }
    .to_u32();
    let img = lki_bytes(old, 7);

    // Seed row 0 at the refs ceiling (254) with exact image `img`.
    let start_refs = u8::MAX - 1;
    g.lki[0] = lki_from_bytes(&img);
    g.lki[0].refs = start_refs;
    g.lki_free[0] &= !1u32;

    let mut w = [0u16; 256];
    let n = group_payload(Some(&img), Some(&img), &[(old, Some(img))], &mut w);
    let ev = Event::new(K::TriggerPend, 1)
        .with_cause(pend::SUBJECT_LKI | pend::SOURCE_LKI | pend::GROUP | pend::GROUP_LKI);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &ev, &w[..n]).expect("pend group");

    assert!(!zone::bit(&g.lki_free, 0), "row 0 must stay live");
    assert_eq!(g.lki[0].refs, start_refs, "row 0 must remain at ceiling");
    assert!(!zone::bit(&g.lki_free, 1), "row 1 must be allocated");
    assert_eq!(g.lki[1].old, old);
    assert_eq!(
        g.lki[1].refs, 3,
        "all three holders must share the single fresh row"
    );
    for i in 2..g.lki.len() {
        assert!(zone::bit(&g.lki_free, i), "row {i} must remain free");
    }

    let drop_ev = Event::new(K::TriggerPut, 2)
        .with_cause(trig_put::DROP)
        .with_c(0);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &drop_ev, &[]).expect("drop group");

    assert!(!zone::bit(&g.lki_free, 0), "row 0 must stay live");
    assert_eq!(g.lki[0].refs, start_refs, "row 0 refs untouched");
    for i in 1..g.lki.len() {
        assert!(
            zone::bit(&g.lki_free, i),
            "spilled row {i} must be freed after drop"
        );
    }
}
