//! A copied triggered ability holds its own references to the LKI rows its
//! original holds (CR 707.10, D17), and casting an Adventure's creature from
//! exile ends its adventure (CR 716.3d, 400.7). Every emit runs armed with
//! zero allocations.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, cast_as, enter_face, pend, pending_to_bytes,
    trig_put,
};
use gx_state::event::stack_word;
use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p)
}

fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for i in 0..8u32 {
        let ev = Event::zone_move(
            0,
            i,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(100 + i);
        em(&mut g, &mut d, ev, &[]).unwrap();
    }
    (g, d)
}

fn used(g: &St, row: u16) -> bool {
    let k = row as usize;
    g.lki_free[k / 32] & (1 << (k % 32)) == 0
}

/// A dies trigger of source 5 pended with a subject LKI row, pushed and put
/// on the stack in slot 20 (D17: the object holds the row); returns the
/// ability object and the row.
fn trigger_on_stack(g: &mut St, d: &mut Dv) -> (ObjRef, u16) {
    let p = Pending {
        source: 5,
        subject: 6,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut w = [0u16; TRIG_RECORD_WORDS + TRIG_LKI_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
    w[TRIG_RECORD_WORDS..].fill(9);
    let ev = Event::new(K::TriggerPend, 1)
        .with_a(0)
        .with_cause(pend::SUBJECT_LKI);
    em(g, d, ev, &w).unwrap();
    let row = g.pending[0].subject_lki;
    assert_ne!(row, NO_LKI);
    let push = Event::new(K::PushAbility, 1)
        .with_seat(1)
        .with_a(20)
        .with_b(5)
        .with_c(1);
    let obj = em(g, d, push, &[]).unwrap();
    let put = Event::new(K::TriggerPut, 1)
        .with_a(obj.to_u32())
        .with_c(0)
        .with_cause(trig_put::PUT);
    em(g, d, put, &[]).unwrap();
    assert!(used(g, row), "the ability holds the row");
    (obj, row)
}

fn copy_of(obj: ObjRef) -> Event {
    Event::new(K::CopyStack, 1)
        .with_seat(1)
        .with_a(21)
        .with_b(obj.to_u32())
}

fn pop(obj: ObjRef) -> Event {
    Event::new(K::PopStack, 1)
        .with_a(obj.to_u32())
        .with_cause(Cause::Resolve as u8)
}

/// CR 707.10, D17: a copy of a dies trigger names the same subject
/// LKI row as its original and holds its own reference: the copy leaving
/// the stack keeps the row for the original, which frees it as it leaves.
/// Before the fix the copy took no reference, so its `PopStack` freed a row
/// the original still named.
#[test]
fn a_copied_trigger_holds_its_own_lki_reference() {
    let (mut g, mut d) = game();
    let (obj, row) = trigger_on_stack(&mut g, &mut d);
    let armed = gx_alloc::check::arm();
    let copy = em(&mut g, &mut d, copy_of(obj), &[]).unwrap();
    assert_eq!(
        g.slots[copy.slot as usize].cast_x,
        g.slots[obj.slot as usize].cast_x
    );
    em(&mut g, &mut d, pop(copy), &[]).unwrap();
    assert!(used(&g, row), "the original still holds the row");
    em(&mut g, &mut d, pop(obj), &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(!used(&g, row), "the last holder frees it");
}

/// D6, D17: rolling back the `CopyStack` restores the row's reference count
/// with everything else (the store is byte-equal to before the copy).
#[test]
fn a_copys_reference_rolls_back() {
    let (mut g, mut d) = game();
    let (obj, row) = trigger_on_stack(&mut g, &mut d);
    let before = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &copy_of(obj), &[]).unwrap();
    assert!(g.lki[row as usize].refs > before.lki[row as usize].refs);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.lki[row as usize].refs, before.lki[row as usize].refs);
    assert!(*g == before, "byte-equal after the rollback");
}

/// CR 716.3d, 400.7: a card on an adventure in exile, cast as
/// its creature from there, leaves its adventure: its owner's `adventures`
/// count goes back to 0. Before the fix `PushSpell` skipped the face carry,
/// so the count stayed raised.
#[test]
fn casting_the_creature_from_exile_ends_the_adventure() {
    let (mut g, mut d) = game();
    let card =
        Event::zone_move(0, 9, pack_dest(zone::hand(0), Pos::Bottom), Cause::Create).with_b(120);
    let card = em(&mut g, &mut d, card, &[]).unwrap();
    let inset = Event::new(K::PushSpell, 1)
        .with_seat(0)
        .with_a(card.to_u32())
        .with_b(1)
        .with_c(u32::from(cast_as::INSET) << 8);
    let card = em(&mut g, &mut d, inset, &[]).unwrap();
    let away = Event::zone_move(
        2,
        card.to_u32(),
        pack_dest(zone::exile(4), Pos::Top),
        Cause::Resolve,
    )
    .with_b(enter_face::ON_ADVENTURE);
    let card = em(&mut g, &mut d, away, &[]).unwrap();
    assert_eq!(g.slots[card.slot as usize].cast_as, cast_as::ON_ADVENTURE);
    assert_eq!(g.seats[0].adventures, 1, "on an adventure (716.3d)");
    let creature = Event::new(K::PushSpell, 3)
        .with_seat(0)
        .with_a(card.to_u32())
        .with_b(1);
    let armed = gx_alloc::check::arm();
    em(&mut g, &mut d, creature, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.slots[card.slot as usize].zone, zone::stack(4));
    assert_eq!(g.seats[0].adventures, 0, "the adventure ended (400.7)");
}

/// CR 707.10, 400.7j: a copy of an ability on the stack takes its own run of
/// the choice words, with the second paid number in word 0
/// (`costs::power_x`), and the original keeps its own after the copy leaves.
#[test]
fn a_copy_takes_its_own_choice_word() {
    let (mut g, mut d) = game();
    let (obj, _) = trigger_on_stack(&mut g, &mut d);
    let word = Event::new(K::StackWord, 1)
        .with_a(obj.to_u32())
        .with_b(5)
        .with_c(stack_word::c(stack_word::CHOICES, 0, 1));
    em(&mut g, &mut d, word, &[]).unwrap();
    let first = |g: &St, o: ObjRef| {
        stack_word::run(g.slots[o.slot as usize].choice_at).map(|(at, _)| g.choices[at])
    };
    assert_eq!(first(&g, obj), Some(5));
    let copy = em(&mut g, &mut d, copy_of(obj), &[]).unwrap();
    assert_eq!(first(&g, copy), Some(5), "the copy has the number");
    em(&mut g, &mut d, pop(copy), &[]).unwrap();
    assert_eq!(first(&g, obj), Some(5), "the original keeps its own");
}
