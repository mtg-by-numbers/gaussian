//! The monstrous designation in the store (#1200, step 1; CR 701.37b):
//! `Designate` / `Undesignate` with `designation::MONSTROUS` (id 12) write
//! `facts::MONSTROUS` (facts word `desig` bit 32, `At::Battlefield`, not
//! carried), never slot `status`; any zone move clears it (CR 701.37b, 400.7),
//! and rollback restores the facts word byte-for-byte.
//!
//! Design: docs/hld/01-store-identity-zones.md, "Facts word and seat facts".

gx_alloc::install!();

use gx_state::event::{EmitError, Event, EventKind as K, designation as des, emit};
use gx_state::event::{open_mark, rollback};
use gx_state::facts::{self, CARRY_MASK};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
}

/// An empty four-seat game with a hand card (slot 0), a battlefield permanent
/// (slot 1) and a graveyard card (slot 2), all seat 0's.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(5));
    let mut d = Box::new(Dv::ZERO);
    for (slot, z) in [
        (0u32, zone::hand(0)),
        (1, zone::battlefield(4)),
        (2, zone::graveyard(0)),
    ] {
        let ev =
            Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(100 + slot);
        em(&mut g, &mut d, ev).unwrap();
    }
    (g, d)
}

fn obj(g: &St, slot: u16) -> u32 {
    g.obj(slot).unwrap().to_u32()
}

/// Moves the hand card (slot 0) onto the stack.
fn cast(g: &mut St, d: &mut Dv) -> u32 {
    let a = obj(g, 0);
    em(g, d, Event::new(K::PushSpell, 1).with_a(a)).unwrap();
    obj(g, 0)
}

fn designate(on: bool, a: u32, id: u8) -> Event {
    let k = if on { K::Designate } else { K::Undesignate };
    Event::new(k, 1).with_a(a).with_c(u32::from(id))
}

fn is_bad(r: Result<ObjRef, EmitError>) -> bool {
    matches!(r, Err(EmitError::BadOperand(_)))
}

/// (a) `Designate(MONSTROUS)` on a battlefield permanent sets
/// `facts::get(facts[slot], facts::MONSTROUS)`.
#[test]
fn a_designate_sets_monstrous_on_battlefield_permanent() {
    let (mut g, mut d) = game();
    let perm = obj(&g, 1);
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 0);
    em(&mut g, &mut d, designate(true, perm, des::MONSTROUS)).unwrap();
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 1);
    assert_eq!(g.facts[1], facts::MONSTROUS.mask());
    // Designating an already-monstrous permanent again is idempotent.
    em(&mut g, &mut d, designate(true, perm, des::MONSTROUS)).unwrap();
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 1);
    assert_eq!(g.facts[0], 0);
    assert_eq!(g.facts[2], 0);
}

/// (b) `Designate(MONSTROUS)` on a card in hand (or graveyard or stack) is
/// `BadOperand`.
#[test]
fn b_designate_off_battlefield_is_bad_operand() {
    let (mut g, mut d) = game();
    let hand = obj(&g, 0);
    assert!(is_bad(em(
        &mut g,
        &mut d,
        designate(true, hand, des::MONSTROUS)
    )));
    assert_eq!(facts::get(g.facts[0], facts::MONSTROUS), 0);

    let gy = obj(&g, 2);
    assert!(is_bad(em(
        &mut g,
        &mut d,
        designate(true, gy, des::MONSTROUS)
    )));
    assert_eq!(facts::get(g.facts[2], facts::MONSTROUS), 0);

    let spell = cast(&mut g, &mut d);
    assert!(is_bad(em(
        &mut g,
        &mut d,
        designate(true, spell, des::MONSTROUS)
    )));
    assert_eq!(facts::get(g.facts[0], facts::MONSTROUS), 0);
}

/// (c) `Undesignate(MONSTROUS)` clears the bit.
#[test]
fn c_undesignate_clears_monstrous() {
    let (mut g, mut d) = game();
    let perm = obj(&g, 1);
    em(&mut g, &mut d, designate(true, perm, des::MONSTROUS)).unwrap();
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 1);
    em(&mut g, &mut d, designate(false, perm, des::MONSTROUS)).unwrap();
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 0);
    assert_eq!(g.facts[1], 0);
}

/// (d) After `Designate(MONSTROUS)`, a `ZoneMove` to the graveyard and back
/// to the battlefield gives a word without the bit (CR 701.37b: a new object).
#[test]
fn d_zone_move_to_graveyard_and_back_clears_monstrous() {
    let (mut g, mut d) = game();
    let perm = obj(&g, 1);
    em(&mut g, &mut d, designate(true, perm, des::MONSTROUS)).unwrap();
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 1);

    let to_gy = Event::zone_move(
        1,
        perm,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    em(&mut g, &mut d, to_gy).unwrap();
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 0);
    assert_eq!(g.facts[1], 0);

    let in_gy = obj(&g, 1);
    let to_bf = Event::zone_move(
        1,
        in_gy,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Effect,
    );
    em(&mut g, &mut d, to_bf).unwrap();
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 0);
    assert_eq!(g.facts[1], 0);
}

/// (e) The bit survives `Tap` and `Untap`, and `status` is unchanged by
/// `Designate(MONSTROUS)` (no `status` bit is used).
#[test]
fn e_survives_tap_and_untap_and_status_is_unchanged() {
    let (mut g, mut d) = game();
    let perm = obj(&g, 1);
    let status_before = g.slots[1].status;

    em(&mut g, &mut d, designate(true, perm, des::MONSTROUS)).unwrap();
    assert_eq!(g.slots[1].status, status_before);
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 1);

    em(&mut g, &mut d, Event::new(K::Tap, 1).with_a(perm)).unwrap();
    assert_ne!(g.slots[1].status & status::TAPPED, 0);
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 1);

    em(&mut g, &mut d, Event::new(K::Untap, 1).with_a(perm)).unwrap();
    assert_eq!(g.slots[1].status, status_before);
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 1);
}

/// (f) Emit then roll back the batch: the facts word and store are byte-equal
/// to before.
#[test]
fn f_rollback_restores_word_byte_equal() {
    let (mut g, mut d) = game();
    let perm = obj(&g, 1);
    let word_before = g.facts[1];
    let snap = *g;

    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    em(&mut g, &mut d, designate(true, perm, des::MONSTROUS)).unwrap();
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 1);
    assert_ne!(g.facts[1], word_before);

    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(g.facts[1].to_le_bytes(), word_before.to_le_bytes());
    assert!(*g == snap);

    // Rollback after Undesignate and after a zone move also restores the bit.
    em(&mut g, &mut d, designate(true, perm, des::MONSTROUS)).unwrap();
    let set_word = g.facts[1];
    let set_snap = *g;
    let m2 = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    em(&mut g, &mut d, designate(false, perm, des::MONSTROUS)).unwrap();
    assert_eq!(facts::get(g.facts[1], facts::MONSTROUS), 0);
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m2, &mut [], &[]).unwrap();
    assert_eq!(g.facts[1].to_le_bytes(), set_word.to_le_bytes());
    assert!(*g == set_snap);
}

/// (g) A stack-to-battlefield move of a spell never carries `MONSTROUS` (it
/// is not in `CARRY_MASK`).
#[test]
fn g_stack_to_battlefield_never_carries_monstrous() {
    const {
        assert!(!facts::MONSTROUS.carry);
        assert!(facts::MONSTROUS.mask() & CARRY_MASK == 0);
    }

    let (mut g, mut d) = game();
    let spell = cast(&mut g, &mut d);
    em(&mut g, &mut d, designate(true, spell, des::GIFT)).unwrap();
    let carried = g.facts[0];
    assert_eq!(facts::get(carried, facts::GIFT), 1);

    // No event can set bit 32 on the stack; poke it directly to prove the
    // carry mask strips it on stack-to-battlefield resolution.
    g.facts[0] = facts::put(carried, facts::MONSTROUS, 1);
    assert_eq!(facts::get(g.facts[0], facts::MONSTROUS), 1);

    let to_bf = Event::zone_move(
        1,
        spell,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Resolve,
    );
    em(&mut g, &mut d, to_bf).unwrap();
    assert_eq!(facts::get(g.facts[0], facts::MONSTROUS), 0);
    assert_eq!(g.facts[0], carried);
}
