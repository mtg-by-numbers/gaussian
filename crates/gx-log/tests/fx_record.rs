//! F32: a recording rolls back with its log. A transition undone under the
//! `Full` journal (CR 734.1 through D6) leaves no action, random result or
//! row of its own in the recording, so the recording still replays to the
//! live store (docs/hld/03-events-journal.md "Invariants and verify";
//! docs/hld/12-state-blob.md "Replication").

gx_alloc::install!();

use gx_log::replay::{Record, ReplayError, replay, verify};
use gx_state::event::{Event, Purpose, SourceFlag, emit, next_batch, open_mark, rollback};
use gx_state::journal::Full;
use gx_state::store::n4;
use gx_state::zone::{self, Pos};

type St = n4::Store;

fn start() -> St {
    let mut st = St::EMPTY;
    for i in 0..20u16 {
        st.create(i, 1000 + i, 0, 0, zone::library(0), Pos::Bottom)
            .unwrap();
    }
    st
}

/// One action: a draw and a recorded coin, folded through `emit` under the
/// `Full` journal whose log is the recording itself. The action is pushed at
/// its commit, after its rows (#487).
fn act(live: &mut St, d: &mut n4::Derived, rec: &mut Record<St>, coin: u32) {
    let turn = next_batch(live).unwrap();
    let top = live.zone_slots(zone::library(0))[0];
    let obj = live.obj(top).unwrap().to_u32();
    emit::<Full, Record<St>, St>(live, d, rec, &Event::draw(turn, 0, obj), &[]).unwrap();
    // The record takes the coin from the `Chance` row itself (#371).
    let ch = Event::chance(turn, Purpose::Coin, 2, coin, SourceFlag::Tape);
    emit::<Full, Record<St>, St>(live, d, rec, &ch, &[]).unwrap();
    rec.push_action(turn as u32).unwrap();
}

/// A rolled-back action leaves nothing in the recording: before F32 its
/// action and its coin stayed while its rows went, so the replay found a
/// coin left on the tape.
#[test]
fn a_rollback_drops_the_actions_and_results_it_undid() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    act(&mut live, &mut d, &mut rec, 1);
    let m = open_mark::<Full, Record<St>, St>(&mut live, &rec).unwrap();
    act(&mut live, &mut d, &mut rec, 0);
    assert_eq!(rec.actions().len(), 2);
    rollback::<Full, Record<St>, St>(&mut live, &mut d, &mut rec, m, &mut [], &[]).unwrap();
    assert_eq!(rec.actions().len(), 1, "the undone action is gone");
    assert_eq!(rec.tape().len(), 3, "one coin left: three tape words");
    act(&mut live, &mut d, &mut rec, 1);
    let r = verify(&rec, &*live).unwrap();
    assert_eq!(r.events, 4);
}

/// Restoring only the ring, as before F32, leaves the undone coin behind.
#[test]
fn restoring_only_the_ring_leaves_the_tape_behind() {
    let mut live = Box::new(start());
    let mut d = Box::new(n4::Derived::ZERO);
    let mut rec = Box::new(Record::new(*live));
    let m = rec.log.mark();
    act(&mut live, &mut d, &mut rec, 1);
    rec.log.restore(m).unwrap();
    assert!(matches!(replay(&rec), Err(ReplayError::TapeLeft { .. })));
    drop(rec);
    let mut rec2 = Box::new(Record::new(start()));
    let m = rec2.log.mark();
    let (mut l2, mut d2) = (Box::new(start()), Box::new(n4::Derived::ZERO));
    act(&mut l2, &mut d2, &mut rec2, 1);
    rec2.restore(m).unwrap();
    assert!(rec2.actions().is_empty() && rec2.tape().is_empty());
    assert_eq!(replay(&rec2).unwrap().events, 0);
}
