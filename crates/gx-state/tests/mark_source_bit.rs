//! The `MARK_SRC` facts-word hint (08 "Lifetimes", `facts::MARK_SRC`): a slot
//! that a trigger record names as its source carries the bit, so a zone move
//! or a spell cast of an object no record names skips the record sweep
//! (CR 400.7, 603.8). The bit is a hint: it is set when a record naming the
//! slot is written, journalled with it, cleared by the object's next zone
//! move (not carried), and a sweep never clears it. Every emit runs armed
//! with zero allocations.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, pending_to_bytes, pflag, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::facts;
use gx_state::journal::{Journal, Undo};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    let armed = gx_alloc::check::arm();
    let r = emit::<J, (), St>(g, d, &mut (), &ev, p);
    assert_eq!(armed.disarm(), 0, "emit allocated");
    r
}

/// Four seats: slots 0 to 7 on the battlefield, slots 8 and 9 in seat 1's
/// hand.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for i in 0..10u32 {
        let z = if i < 8 {
            zone::battlefield(4)
        } else {
            zone::hand(1)
        };
        let ev = Event::zone_move(0, i, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((100 + i) | 1 << 24);
        em::<Undo>(&mut g, &mut d, ev, &[]).unwrap();
    }
    (g, d)
}

fn obj(g: &St, slot: u16) -> ObjRef {
    g.obj(slot).unwrap()
}

fn has_bit(g: &St, o: ObjRef) -> bool {
    g.facts
        .get(usize::from(o.slot))
        .is_some_and(|w| w & facts::MARK_SRC.mask() != 0)
}

fn used_records(g: &St) -> usize {
    (0..g.trig_records.len())
        .filter(|&i| g.trig_free[i / 32] & (1 << (i % 32)) == 0)
        .count()
}

/// A state trigger of `src` (CR 603.8) pends and goes on the stack: its
/// `TriggerPend` writes the record naming `src`.
fn state_trigger(g: &mut St, d: &mut Dv, src: ObjRef, stack_slot: u32) {
    let row = (0..g.pending.len())
        .find(|&i| g.pending_free[i / 32] & (1 << (i % 32)) != 0)
        .unwrap();
    let p = Pending {
        source: src.to_u32(),
        subject: src.to_u32(),
        ability: 1,
        flags: pflag::STATE,
        controller: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    em::<Undo>(g, d, Event::new(K::TriggerPend, 1).with_a(row as u32), &w).unwrap();
    let push = Event::new(K::PushAbility, 1)
        .with_seat(1)
        .with_a(stack_slot)
        .with_b(src.to_u32())
        .with_c(1);
    let ab = em::<Undo>(g, d, push, &[]).unwrap();
    let put = Event::new(K::TriggerPut, 1)
        .with_a(ab.to_u32())
        .with_c(row as u32)
        .with_cause(trig_put::PUT);
    em::<Undo>(g, d, put, &[]).unwrap();
}

fn to_graveyard(o: ObjRef) -> Event {
    Event::zone_move(
        1,
        o.to_u32(),
        pack_dest(zone::graveyard(1), Pos::Top),
        Cause::Effect,
    )
}

/// (a) CR 603.8, 08 "Lifetimes": the record of a state trigger names its
/// source, so the source's slot carries `MARK_SRC`; a slot no record names
/// does not.
#[test]
fn a_record_marks_its_source_slot() {
    let (mut g, mut d) = game();
    let (a, b) = (obj(&g, 2), obj(&g, 3));
    state_trigger(&mut g, &mut d, a, 300);
    assert_eq!(used_records(&g), 1);
    assert!(has_bit(&g, a), "the record's source carries the bit");
    assert!(!has_bit(&g, b), "a slot no record names does not");
}

/// (b) CR 400.7: moving the source frees its record exactly as before, and a
/// rollback to a mark taken before the move restores the record row, the
/// free word and the hint byte-exactly.
#[test]
fn moving_the_source_frees_its_record_and_rolls_back() {
    let (mut g, mut d) = game();
    let a = obj(&g, 2);
    state_trigger(&mut g, &mut d, a, 300);
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    em::<Undo>(&mut g, &mut d, to_graveyard(a), &[]).unwrap();
    assert_eq!(
        used_records(&g),
        0,
        "400.7: the record goes with the object"
    );
    assert!(g.trig_records.iter().all(|r| r.source != a.to_u32()));
    assert!(!has_bit(&g, obj(&g, 2)), "the new object carries no bit");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "store byte-equal after the rollback");
}

/// (c) A rollback to a mark taken before the record was written clears the
/// hint again: the slot bytes equal the pre-mark store.
#[test]
fn a_rollback_before_the_record_clears_the_bit() {
    let (mut g, mut d) = game();
    let a = obj(&g, 2);
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    state_trigger(&mut g, &mut d, a, 300);
    assert!(has_bit(&g, a));
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(!has_bit(&g, a), "the bit is gone with the record");
    assert!(*g == snap, "store byte-equal after the rollback");
}

/// (d) A record freed without its source moving (its trigger left the
/// stack, CR 603.8) may leave the bit on a living object: the source's next
/// move is still correct and clears it.
#[test]
fn a_stale_bit_costs_nothing_but_a_walk() {
    let (mut g, mut d) = game();
    let a = obj(&g, 2);
    state_trigger(&mut g, &mut d, a, 300);
    let ab = obj(&g, 300);
    let pop = Event::new(K::PopStack, 1)
        .with_a(ab.to_u32())
        .with_cause(Cause::Resolve as u8);
    em::<Undo>(&mut g, &mut d, pop, &[]).unwrap();
    em::<Undo>(
        &mut g,
        &mut d,
        Event::new(K::TurnBegin, 1).with_seat(2),
        &[],
    )
    .unwrap();
    assert_eq!(used_records(&g), 0, "the record is freed");
    let records = (g.trig_records, g.trig_free);
    em::<Undo>(&mut g, &mut d, to_graveyard(a), &[]).unwrap();
    assert_eq!((g.trig_records, g.trig_free), records);
    assert!(!has_bit(&g, obj(&g, 2)), "the move clears a stale bit");
}

/// (e) CR 601.2a, 400.7: casting a card that a record names frees the record
/// as a zone move does, and rolls back byte-exactly.
#[test]
fn casting_the_source_frees_its_record() {
    let (mut g, mut d) = game();
    let card = obj(&g, 8);
    state_trigger(&mut g, &mut d, card, 300);
    assert!(has_bit(&g, card));
    let snap = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let cast = Event::new(K::PushSpell, 1)
        .with_seat(1)
        .with_a(card.to_u32())
        .with_b(7);
    em::<Undo>(&mut g, &mut d, cast, &[]).unwrap();
    assert_eq!(used_records(&g), 0, "the record goes with the card");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == snap, "store byte-equal after the rollback");
}

/// (f) A move of an object no record names leaves the record table
/// byte-identical and journals what the same move journals with no record
/// at all (no sweep row).
#[test]
fn a_move_of_an_unnamed_object_journals_no_sweep() {
    let undo_of = |with_record: bool| {
        let (mut g, mut d) = game();
        if with_record {
            let a = obj(&g, 2);
            state_trigger(&mut g, &mut d, a, 300);
        }
        let b = obj(&g, 3);
        let records = (g.trig_records, g.trig_free);
        let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        let before = g.mark_buffer.head();
        em::<Undo>(&mut g, &mut d, to_graveyard(b), &[]).unwrap();
        let used = g.mark_buffer.head() - before;
        assert_eq!((g.trig_records, g.trig_free), records);
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        used
    };
    assert_eq!(undo_of(true), undo_of(false));
}
