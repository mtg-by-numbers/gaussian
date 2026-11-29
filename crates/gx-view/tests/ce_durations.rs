//! Durations and timestamps: the duration watch ends every 611.2 duration at
//! its point, `CeEnd` frees the record, `CeAdd` stamps from the header
//! counter (613.7b), and simultaneous stamps go in APNAP order with each
//! player's chosen order (613.7m, D15). Nothing allocates.
//! (docs/hld/06-layers.md "Durations", "Timestamps"; CR 514.2, 611.2a,
//! 611.2b, 613.7, 613.7m, 101.4.)

gx_alloc::install!();

use gx_state::event::emit::{RECORD_WORDS, dur, record_to_words};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::stamp::{Pending, apnap_rank, needs_choice, stamp_order};
use gx_view::ce::{self, Point};

type St = n4::Store;
type Dv = n4::Derived;

fn add(g: &mut St, d: &mut Dv, k: u32, src: u32, kind: u8, until: u32, ctl: u8) {
    let mut r = CeRecord {
        src,
        routine: 100,
        dur_kind: kind,
        until,
        ..CeRecord::ZERO
    };
    r.set_controller(ctl);
    let mut p = [0u16; RECORD_WORDS];
    assert!(record_to_words(&r, &mut p));
    let ev = Event::new(EventKind::CeAdd, 0).with_c(k);
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &p).unwrap();
}

fn end_all(g: &mut St, d: &mut Dv, at: Point) -> usize {
    let mut out = [0u16; 16];
    let n = ce::watch(&*g, at, &mut out);
    for &k in &out[..n] {
        let ev = Event::new(EventKind::CeEnd, 0).with_c(k as u32);
        emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
    }
    n
}

fn live(g: &St) -> u32 {
    (0..g.ce.len() as u32)
        .filter(|&k| g.ce_free[k as usize / 32] & (1 << (k % 32)) == 0)
        .count() as u32
}

/// 611.2a, 611.2b, 514.2: each duration ends at its own point and no other.
#[test]
fn every_duration_ends_through_the_watch() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for s in 0..2 {
        let ev = Event::zone_move(0, s, bf, Cause::Create).with_b(1);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let a = g.obj(0).unwrap().to_u32();
    let b = g.obj(1).unwrap().to_u32();
    let armed = gx_alloc::check::arm();
    add(&mut g, &mut d, 0, a, dur::END_OF_TURN, 0, 0);
    add(&mut g, &mut d, 1, a, dur::UNTIL_STEP, 7, 0);
    add(&mut g, &mut d, 2, a, dur::WHILE_ON_BATTLEFIELD, b, 0);
    add(&mut g, &mut d, 3, a, dur::UNTIL_YOUR_NEXT_TURN, 0, 2);
    add(&mut g, &mut d, 4, a, dur::INDEFINITE, 0, 0);
    add(&mut g, &mut d, 5, a, dur::WHILE_CONTROLLED, a, 0);
    assert_eq!(live(&g), 6);
    assert_eq!(
        end_all(&mut g, &mut d, Point::Check),
        0,
        "conditions still hold"
    );
    assert_eq!(end_all(&mut g, &mut d, Point::StepBegins(6)), 0);
    assert_eq!(end_all(&mut g, &mut d, Point::StepBegins(7)), 1);
    assert_eq!(end_all(&mut g, &mut d, Point::TurnBegins(1)), 0);
    assert_eq!(end_all(&mut g, &mut d, Point::TurnBegins(2)), 1);
    let ev = Event::zone_move(
        0,
        b,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    assert_eq!(
        end_all(&mut g, &mut d, Point::Check),
        1,
        "its object left the battlefield"
    );
    assert_eq!(end_all(&mut g, &mut d, Point::Cleanup), 1);
    assert_eq!(live(&g), 2, "indefinite and still controlled");
    assert_eq!(armed.disarm(), 0);
}

/// 613.7b: a `CeAdd` takes the next stamp; later effects have later stamps.
/// A `CeAdd` into a used row, or a `CeEnd` of a free one, is refused and
/// changes nothing.
#[test]
fn ce_add_stamps_and_refuses_bad_rows() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    let t0 = g.header.next_ts;
    add(&mut g, &mut d, 3, 0, dur::INDEFINITE, 0, 0);
    add(&mut g, &mut d, 1, 0, dur::INDEFINITE, 0, 0);
    assert_eq!(g.ce[3].ts, t0);
    assert_eq!(g.ce[1].ts, t0 + 1);
    let before = (g.ce, g.ce_free, g.header.next_ts);
    let p = [0u16; RECORD_WORDS];
    let used = Event::new(EventKind::CeAdd, 0).with_c(3);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &used, &p).is_err());
    let free = Event::new(EventKind::CeEnd, 0).with_c(0);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &free, &[]).is_err());
    let short = Event::new(EventKind::CeAdd, 0).with_c(0);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &short, &p[..3]).is_err());
    assert_eq!((g.ce, g.ce_free, g.header.next_ts), before);
    assert_eq!(armed.disarm(), 0);
}

/// 613.7m, 101.4: simultaneous stamps go in APNAP order from the active
/// seat, then each player's chosen order; a choice is needed only when two
/// of one player's objects have parts in one layer.
#[test]
fn simultaneous_stamps_are_apnap_then_chosen() {
    assert_eq!([0, 1, 2, 3].map(|s| apnap_rank(2, 4, s)), [2, 3, 0, 1]);
    let mut items = [
        Pending {
            seat: 1,
            slot: 9,
            chosen: 0,
        },
        Pending {
            seat: 2,
            slot: 4,
            chosen: 1,
        },
        Pending {
            seat: 2,
            slot: 5,
            chosen: 0,
        },
        Pending {
            seat: 0,
            slot: 1,
            chosen: 0,
        },
    ];
    stamp_order(2, 4, &mut items);
    assert_eq!(items.map(|p| p.slot), [5, 4, 1, 9]);
    let layers = [1 << 10, 1 << 10, 1 << 3, 0];
    assert!(needs_choice(&items, &layers, 2));
    assert!(!needs_choice(&items, &layers, 0));
}
