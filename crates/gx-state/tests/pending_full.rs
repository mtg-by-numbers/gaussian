//! The pending area of each store (08 "Data", #6576): every row takes a trigger, one more is
//! a counted capacity stall that writes nothing, and a rollback gives every row back.

gx_alloc::install!();

use gx_state::event::emit::{NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, pending_to_bytes};
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{Capacity, CapacityExceeded, NoJournal, Undo};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{n2, n4, n8, older_pending_rows};
use gx_state::zone::{self, Cause, Pos, pack_dest};

macro_rules! full {
    ($name:ident, $m:ident, $rows:literal) => {
        #[test]
        fn $name() {
            type St = $m::Store;
            assert_eq!($m::PENDING_ROWS, $rows);
            assert!($m::PENDING_ROWS >= older_pending_rows($m::S));
            let mut g = Box::new(St::EMPTY);
            let mut d = Box::new($m::Derived::ZERO);
            let to = pack_dest(zone::battlefield($m::N), Pos::Bottom);
            let ev = Event::zone_move(0, 0, to, Cause::Create).with_b(100);
            emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &ev, &[]).unwrap();
            let source = g.obj(0).expect("live").to_u32();
            let snap = g.clone();
            let mark = open_mark::<Undo, (), St>(&mut *g, &()).unwrap();
            let mut pend = |g: &mut St, n: u16| {
                let p = Pending {
                    source,
                    subject: source,
                    ability: 1,
                    amount: n,
                    source_lki: NO_LKI,
                    subject_lki: NO_LKI,
                    ..Pending::ZERO
                };
                let mut w = [0u16; TRIG_RECORD_WORDS];
                assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
                let ev = Event::new(K::TriggerPend, 1);
                emit::<Undo, (), St>(g, &mut *d, &mut (), &ev, &w).map(|_| ())
            };
            for n in 0..$rows {
                pend(&mut *g, n).expect("a row is free");
            }
            assert!((0..$rows).all(|i| g.pending[i].amount == i as u16));
            assert!((0..$rows).all(|i| !zone::bit(&g.pending_free, i)));
            let before = g.clone();
            let full = CapacityExceeded {
                what: Capacity::Pending,
                need: 1,
                free: 0,
            };
            assert_eq!(pend(&mut *g, $rows), Err(EmitError::Capacity(full)));
            assert!(g.pending == before.pending && g.pending_free == before.pending_free);
            // The fork copies rows up to the last one in use: all of them here, and none is
            // left behind when it copies the empty table back.
            let mut copy = Box::new(St::EMPTY);
            gx_state::fork::$m::copy_store(&g, &mut copy);
            assert!(copy.pending == g.pending && copy.pending_free == g.pending_free);
            gx_state::fork::$m::copy_store(&snap, &mut copy);
            assert!(copy.pending == snap.pending && copy.pending_free == snap.pending_free);
            rollback::<Undo, (), St>(&mut *g, &mut *d, &mut (), mark, &mut [], &[]).unwrap();
            assert!(*g == *snap, "rollback is byte-equal");
        }
    };
}

full!(eighty_triggers_wait_at_two_seats, n2, 80);
full!(two_hundred_fifteen_triggers_wait_at_four_seats, n4, 215);
full!(three_hundred_twenty_triggers_wait_at_eight_seats, n8, 320);
