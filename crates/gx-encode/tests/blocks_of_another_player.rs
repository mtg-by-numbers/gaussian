//! CR 509.1a: an effect may have another player choose which creatures block, and how. The seat that
//! answers reads the list from its own view: each action names the blocker, which another player
//! controls, and the attacker as objects that seat lists; the player whose creatures they are is told
//! that it is not theirs to answer. Slots and cards are invented.

gx_alloc::install!();

use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::encoder::EncodeError;
use gx_encode::view::{Board, Named, Pending, SeatView};
use gx_state::event::{Event, EventKind, emit};
use gx_state::store::ObjRef;
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

/// The attacker, seat 0's, and the blocker, seat 1's.
const ATTACKER: u32 = 4;
const BLOCKER: u32 = 5;

#[test]
fn the_answering_seat_reads_another_players_blocks_from_its_own_view() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for (slot, owner) in [(ATTACKER, 0u32), (BLOCKER, 1)] {
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create).with_b((200 + slot) | owner << 24);
        assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
    }
    let attacker = ObjRef {
        slot: ATTACKER as u16,
        incarnation: g.slots[ATTACKER as usize].incarnation,
    };
    let ev = Event::new(EventKind::DeclareAttacker, 0).with_a(attacker.to_u32()).with_b(1);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());

    let codes = [code(class::BLOCK, BLOCKER << 12), code(class::DONE, 0)];
    let p = Pending {
        kind: DecisionKind::DeclareBlockers,
        topic: Topic::Plain,
        answerer: 0,
        frame: 0,
        codes: &codes,
        names: &[],
        name_count: 0,
        facts: None,
        wanted: None,
    };
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let at = |card: u32| v.objects().position(|o| u32::from(o.card) == 200 + card);
    let acts: Vec<_> = v.options(&p).expect("seat 0 answers").iter().collect();
    let listed = |n: Named| match n {
        Named::Object(i) => Some(usize::from(i)),
        _ => None,
    };
    assert_eq!(listed(acts[0].subject), at(BLOCKER));
    assert_eq!(listed(acts[0].attacker), at(ATTACKER));
    assert!(at(BLOCKER).is_some() && at(ATTACKER).is_some());

    let theirs = SeatView::new(Board::new(&mut *g, None), 1);
    assert!(matches!(theirs.options(&p), Err(EncodeError::NotAnswerer { answerer: 0, seat: 1 })));
}
