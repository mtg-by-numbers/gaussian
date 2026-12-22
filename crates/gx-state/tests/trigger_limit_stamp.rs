//! "This ability triggers only once each turn" (CR 603.2h): a `TriggerPend` whose
//! record has `pflag::ONCE_EACH_TURN` stamps the turn on the trigger's record,
//! whatever the row carries beside it: no image, a subject's or a source's image,
//! an event group of live members, or one of departed members (#6758: the group
//! forms wrote no stamp). A record without the flag stamps nothing, and rollback
//! is byte-exact.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, pend, pending_to_bytes, pflag,
};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

const TURN: u32 = 3;

/// A permanent in slot 0 on turn [`TURN`].
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let ev = Event::zone_move(0, 0, pack_dest(zone::battlefield(4), Pos::Bottom), Cause::Create)
        .with_b(100);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &ev, &[]).unwrap();
    g.turn_plan.turn_no = TURN;
    (g, d)
}

/// The payload of a trigger of `source` with record flags `flags` and the
/// images and the one-member group `cause` names; returns its length.
fn payload(source: u32, flags: u8, cause: u8, w: &mut [u16]) -> usize {
    let p = Pending {
        source,
        subject: source,
        ability: 1,
        flags,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut img = [0u8; Lki::SIZE];
    img[..4].copy_from_slice(&source.to_le_bytes());
    assert!(bytes_to_words(&pending_to_bytes(&p), w));
    let mut at = TRIG_RECORD_WORDS;
    let image = |w: &mut [u16], at: &mut usize| {
        assert!(bytes_to_words(&img, &mut w[*at..]));
        *at += TRIG_LKI_WORDS;
    };
    for bit in [pend::SUBJECT_LKI, pend::SOURCE_LKI] {
        if cause & bit != 0 {
            image(w, &mut at);
        }
    }
    if cause & pend::GROUP != 0 {
        w[at] = 1;
        w[at + 1] = source as u16;
        w[at + 2] = (source >> 16) as u16;
        at += 3;
    }
    if cause & pend::GROUP_LKI != 0 {
        image(w, &mut at);
    }
    at
}

#[test]
fn a_limited_trigger_stamps_its_turn_whatever_its_row_carries() {
    for cause in [
        0,
        pend::SUBJECT_LKI,
        pend::SUBJECT_LKI | pend::SOURCE_LKI,
        pend::GROUP,
        pend::GROUP | pend::SUBJECT_LKI,
        pend::GROUP | pend::GROUP_LKI,
    ] {
        for flags in [pflag::ONCE_EACH_TURN, 0] {
            let (mut g, mut d) = game();
            let source = g.obj(0).expect("live").to_u32();
            let mut w = [0u16; 256];
            let n = payload(source, flags, cause, &mut w);
            let snap = g.clone();
            let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
            let ev = Event::new(K::TriggerPend, 1).with_cause(cause);
            emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &ev, &w[..n]).expect("pends");
            let stamps: Vec<_> = (0..g.trig_records.len())
                .filter(|&i| !zone::bit(&g.trig_free, i))
                .map(|i| (g.trig_records[i].source, g.trig_records[i].last_turn()))
                .collect();
            let want = if flags == 0 { vec![] } else { vec![(source, TURN as u16)] };
            assert_eq!(stamps, want, "cause {cause:#x} flags {flags:#x}");
            rollback::<Undo, (), St>(&mut *g, &mut *d, &mut (), m, &mut [], &[]).unwrap();
            assert!(*g == *snap, "cause {cause:#x}: rollback is byte-equal");
        }
    }
}
