//! An effect's "attacks that player this turn if able" (CR 508.1d, 702.141a):
//! a rule part marked `ATTACK_PLAYER`, the seat in its record's `regs[1]`. Four seats.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::act;
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_view::derive::PullCx;

/// Writes the record of "`o` attacks `seat` if able".
fn attack_player(w: &mut W, o: ObjRef, controller: u8, seat: i16) {
    let free = |m: &[u32], i: usize| m[i / 32] & (1 << (i % 32)) != 0;
    let k = (0..w.g.ce.len()).find(|&k| free(&w.g.ce_free, k)).expect("a free record");
    let mut r = CeRecord {
        src: o.to_u32(),
        scope: o.to_u32(),
        routine: ATTACK_PLAYER_ROUTINE,
        dur_kind: dur::END_OF_TURN,
        regs: [0, seat, 0],
        ..CeRecord::ZERO
    };
    r.set_controller(controller);
    r.set_flags(ce_flag::LOCKED);
    let mut payload = vec![0u16; RECORD_WORDS];
    assert!(record_to_words(&r, &mut payload));
    let ev = Event::new(EventKind::CeAdd, 0).with_a(0).with_c(k as u32);
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    act::act::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &mut pcx, &[ev], &[], &payload).unwrap();
}

/// The seats `o` may attack in a declare-attackers decision.
fn offered(w: &mut W, d: &Decision, o: ObjRef) -> [bool; 4] {
    let codes = w.codes(d);
    core::array::from_fn(|s| codes.contains(&W::attack_code(o, s as u32)))
}

/// Red before: the creature was offered every seat and `DONE`.
#[test]
fn a_creature_told_to_attack_a_player_attacks_that_player() {
    let mut w = W::new(401);
    let a = w.active();
    let target = next_seat(next_seat(next_seat(a)));
    let (mine, other) = (w.create(BEAR, a), w.create(BEAR, a));
    attack_player(&mut w, mine, a, i16::from(target));
    let d = w.to(DecisionKind::DeclareAttackers);
    let at = offered(&mut w, &d, mine);
    assert_eq!(at.iter().filter(|&&x| x).count(), 1, "{at:?}");
    assert!(at[usize::from(target)], "{at:?}");
    assert!(!w.codes(&d).contains(&code(class::DONE, 0)), "must attack: no DONE");
    let Outcome::Decision(next) = w.pick(&d, W::attack_code(mine, u32::from(target))) else {
        panic!("a declare decision follows");
    };
    assert!(offered(&mut w, &next, other).iter().filter(|&&x| x).count() > 1);
}

/// The named seat has left: no requirement remains.
#[test]
fn a_creature_told_to_attack_a_player_who_left_is_free() {
    let mut w = W::new(402);
    let a = w.active();
    let gone = next_seat(next_seat(next_seat(a)));
    let mine = w.create(BEAR, a);
    attack_player(&mut w, mine, a, i16::from(gone));
    w.g.header.seat_fields[core::mem::offset_of!(SeatHeader, left)] |= 1 << gone;
    let d = w.to(DecisionKind::DeclareAttackers);
    let at = offered(&mut w, &d, mine);
    assert!(at[usize::from(next_seat(a))] && at[usize::from(next_seat(next_seat(a)))], "{at:?}");
    assert!(w.codes(&d).contains(&code(class::DONE, 0)), "no requirement left");
}
