//! `ShieldUse` and the "once" shield (CR 615.8; 07 "Shield lifetime"): a "prevent all the
//! next time" shield ends at its first use; an "all" shield without the flag keeps its amount.

gx_alloc::install!();

use gx_state::event::emit::{SHIELD_WORDS, shield_flag, shield_to_words};
use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    EmitDerived, EmitError, Event, EventKind as K, WRITES, emit, facet, open_mark, rollback,
};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
}

fn used_all(flags: u8) -> (bool, u16) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    g.shields_free[0] &= !1;
    g.shields[0].remaining = 0xFFFF;
    g.shields[0].flags = flags;
    let armed = gx_alloc::check::arm();
    em(
        &mut g,
        &mut d,
        Event::new(K::ShieldUse, 1).with_b(3).with_c(0),
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    (g.shields_free[0] & 1 != 0, g.shields[0].remaining)
}

/// CR 615.8: "the next time" with no amount (all) is used once and ends.
#[test]
fn a_once_all_shield_ends_at_its_first_use() {
    assert_eq!(used_all(shield_flag::ONCE), (true, 0));
}

/// CR 615.7: "prevent all damage this turn" keeps preventing.
#[test]
fn an_all_shield_without_once_stays() {
    assert_eq!(used_all(0), (false, 0xFFFF));
}

/// A used-up shield's row is zeroed when it is freed, as a never-used
/// row is, so the blob carries no dead shield; a rollback restores the
/// whole row (D6). Before the fix the freed row kept its recipient, source
/// and flags.
#[test]
fn a_freed_shield_row_is_zeroed_and_rolls_back_whole() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let live = Shield {
        recipient: 0x0001_0005,
        source: 0x0001_0007,
        remaining: 2,
        source_filter: 9,
        rider: 4,
        bits_controller: 0x21,
        flags: shield_flag::REGENERATION,
    };
    g.shields_free[0] &= !(1 << 3);
    g.shields[3] = live;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldUse, 1).with_b(5).with_c(3),
        &[],
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_ne!(g.shields_free[0] & (1 << 3), 0, "freed");
    assert!(g.shields[3] == Shield::ZERO, "the freed row is zero");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(g.shields[3] == live, "rollback restores the whole row");
    assert_eq!(g.shields_free[0] & (1 << 3), 0);
}

/// CR 615.1a, 615.7: `ShieldAdd` takes a free row, writes the staged 8-word
/// record, clears its free bit, and rolls back byte-equal to before the mark.
#[test]
fn shield_add_takes_a_free_row_and_rolls_back() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let before = Box::new(*g);
    let live = Shield {
        recipient: 1,
        source: 0x0001_0007,
        remaining: 5,
        source_filter: 9,
        rider: 4,
        bits_controller: 0x21,
        flags: shield_flag::REGENERATION,
    };
    let mut words = [0u16; SHIELD_WORDS + 2];
    assert!(shield_to_words(&live, &mut words[2..]));
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldAdd, 1).with_a(2).with_c(3),
        &words,
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(g.shields[3] == live, "staged row written");
    assert_eq!(g.shields_free[0] & (1 << 3), 0, "free bit cleared");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == *before, "rollback restores store byte-equal");
}

/// `ShieldAdd` refuses a row that is already in use, past the pool, with a
/// short payload, or with `remaining == 0`.
#[test]
fn shield_add_refuses_a_used_row() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let sh = Shield {
        recipient: 0,
        remaining: 4,
        ..Shield::ZERO
    };
    let mut words = [0u16; SHIELD_WORDS];
    assert!(shield_to_words(&sh, &mut words));
    let ev = Event::new(K::ShieldAdd, 1).with_a(0).with_c(3);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &words).unwrap();
    let after = Box::new(*g);
    assert_eq!(
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &words),
        Err(EmitError::BadOperand(K::ShieldAdd))
    );
    assert!(*g == *after, "refused add leaves store untouched");
    // Out-of-range row, short payload, and zero remaining are also refused.
    let past = g.shields.len() as u32;
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::ShieldAdd, 1).with_c(past),
            &words,
        ),
        Err(EmitError::BadOperand(K::ShieldAdd))
    );
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::ShieldAdd, 1).with_c(0),
            &words[..SHIELD_WORDS - 1],
        ),
        Err(EmitError::BadOperand(K::ShieldAdd))
    );
    let mut zero = [0u16; SHIELD_WORDS];
    assert!(shield_to_words(&Shield::ZERO, &mut zero));
    assert_eq!(
        emit::<NoJournal, (), St>(
            &mut g,
            &mut d,
            &mut (),
            &Event::new(K::ShieldAdd, 1).with_c(0),
            &zero,
        ),
        Err(EmitError::BadOperand(K::ShieldAdd))
    );
    assert!(*g == *after, "refused adds leave store untouched");
}

/// CR 615.1a, 615.7: a shield added by `ShieldAdd` is reduced and freed by
/// `ShieldUse` 5, and another added row is freed by `ShieldEnd`.
#[test]
fn shield_add_then_use_then_end() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let sh = Shield {
        recipient: 2,
        remaining: 5,
        ..Shield::ZERO
    };
    let mut words = [0u16; SHIELD_WORDS];
    assert!(shield_to_words(&sh, &mut words));
    let armed = gx_alloc::check::arm();
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldAdd, 1).with_a(0).with_c(1),
        &words,
    )
    .unwrap();
    assert_eq!(g.shields_free[0] & (1 << 1), 0);
    assert_eq!(g.shields[1].remaining, 5);
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldUse, 2).with_b(5).with_c(1),
        &[],
    )
    .unwrap();
    assert_ne!(g.shields_free[0] & (1 << 1), 0, "ShieldUse 5 frees row");
    assert!(g.shields[1] == Shield::ZERO);
    // Re-add on the same row and end with ShieldEnd.
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldAdd, 3).with_a(0).with_c(1),
        &words,
    )
    .unwrap();
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::ShieldEnd, 4).with_c(1),
        &[],
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_ne!(g.shields_free[0] & (1 << 1), 0, "ShieldEnd frees row");
    assert!(g.shields[1] == Shield::ZERO);
}

fn spawn(g: &mut St, d: &mut Dv, slot: u32, dst: u32, card: u32) -> ObjRef {
    let ev = Event::zone_move(0, slot, dst, Cause::Create).with_b(card);
    em(g, d, ev).unwrap()
}

fn add_shield(g: &mut St, d: &mut Dv, row: u32, sh: Shield) {
    let mut words = [0u16; SHIELD_WORDS];
    assert!(shield_to_words(&sh, &mut words));
    emit::<NoJournal, (), St>(
        g,
        d,
        &mut (),
        &Event::new(K::ShieldAdd, 1).with_a(0).with_c(row),
        &words,
    )
    .unwrap();
}

/// CR 400.7b, 609.7a, 615.8: moving a permanent spell from the stack to the
/// battlefield re-keys live shields naming it in `source` or `recipient` to its
/// new ObjRef, bumps `SHIELDS`, stays within `WRITES[ZoneMove]`, and rolls back
/// byte-equal.
#[test]
fn shield_carry_on_stack_to_battlefield_and_rollback() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let stack = pack_dest(zone::stack(n4::N), Pos::Top);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let old = spawn(&mut g, &mut d, 0, stack, 10);
    let other = spawn(&mut g, &mut d, 1, stack, 11);
    let mk = |recipient, source| Shield {
        recipient,
        source,
        remaining: 0xFFFF,
        flags: shield_flag::ONCE,
        ..Shield::ZERO
    };
    add_shield(&mut g, &mut d, 0, mk(1, old.to_u32()));
    add_shield(&mut g, &mut d, 1, mk(old.to_u32(), 0));
    add_shield(&mut g, &mut d, 2, mk(old.to_u32(), old.to_u32()));
    add_shield(&mut g, &mut d, 3, mk(0, other.to_u32()));

    let before = Box::new(*g);
    let gen0 = EmitDerived::regions(&mut *d).generation(facet::bit::SHIELDS as usize);
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let mv = Event::zone_move(2, old.to_u32(), bf, Cause::Resolve);
    let armed = gx_alloc::check::arm();
    let new = emit::<Undo, (), St>(&mut g, &mut d, &mut (), &mv, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_ne!(new, old);
    assert_eq!(before.touched(&g) & !WRITES[K::ZoneMove as usize], 0);
    let gen1 = EmitDerived::regions(&mut *d).generation(facet::bit::SHIELDS as usize);
    assert_eq!(gen1, gen0 + 1, "re-keyed shield rows bump SHIELDS");
    assert_eq!((g.shields[0].recipient, g.shields[0].source), (1, new.to_u32()));
    assert_eq!((g.shields[1].recipient, g.shields[1].source), (new.to_u32(), 0));
    assert_eq!(
        (g.shields[2].recipient, g.shields[2].source),
        (new.to_u32(), new.to_u32())
    );
    assert_eq!((g.shields[3].recipient, g.shields[3].source), (0, other.to_u32()));

    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == *before, "rollback restores carried shield rows byte-equal");
    let gen2 = EmitDerived::regions(&mut *d).generation(facet::bit::SHIELDS as usize);
    assert!(gen2 > gen1, "rollback bumps SHIELDS");
}

/// CR 400.7, 400.7b: non-resolution moves (stack to graveyard, hand to
/// battlefield, battlefield to graveyard) and moves with no matching shield
/// leave shields untouched and do not bump `SHIELDS`.
#[test]
fn shield_carry_skips_non_resolution_moves() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let stack = pack_dest(zone::stack(n4::N), Pos::Top);
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    let hand = pack_dest(zone::hand(0), Pos::Top);
    let spell = spawn(&mut g, &mut d, 0, stack, 10);
    let perm = spawn(&mut g, &mut d, 1, bf, 11);
    let card = spawn(&mut g, &mut d, 2, hand, 12);
    let plain = spawn(&mut g, &mut d, 3, stack, 13);
    let mk = |recipient, source| Shield {
        recipient,
        source,
        remaining: 0xFFFF,
        flags: shield_flag::ONCE,
        ..Shield::ZERO
    };
    add_shield(&mut g, &mut d, 0, mk(1, spell.to_u32()));
    add_shield(&mut g, &mut d, 1, mk(1, perm.to_u32()));
    add_shield(&mut g, &mut d, 2, mk(1, card.to_u32()));

    let gen0 = EmitDerived::regions(&mut *d).generation(facet::bit::SHIELDS as usize);
    em(&mut g, &mut d, Event::zone_move(1, spell.to_u32(), gy, Cause::Counter)).unwrap();
    em(&mut g, &mut d, Event::zone_move(2, perm.to_u32(), gy, Cause::Destroy)).unwrap();
    em(&mut g, &mut d, Event::zone_move(3, card.to_u32(), bf, Cause::Effect)).unwrap();
    em(&mut g, &mut d, Event::zone_move(4, plain.to_u32(), bf, Cause::Resolve)).unwrap();
    let gen1 = EmitDerived::regions(&mut *d).generation(facet::bit::SHIELDS as usize);
    assert_eq!(gen1, gen0, "no carried shield: SHIELDS generation stays quiet");
    assert_eq!(g.shields[0].source, spell.to_u32());
    assert_eq!(g.shields[1].source, perm.to_u32());
    assert_eq!(g.shields[2].source, card.to_u32());
}
