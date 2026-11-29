//! Review and audit fixes in the folds (REVIEW-main F5, F9, F10, F20, F21;
//! AUDIT-w5 W5-1, W5-2): an attach chain whose host ceases to exist, the
//! commander write-sets, a land played by a seat that does not own it, a
//! token shuffled into a library, and an attack by a stolen creature.
//! CR 400.7, 704.5m, 701.3, 903.8, 903.3, 305.2, 701.24, 111.7, 508.1a,
//! 508.1b, 613.1b; D6, D12, D20.

gx_alloc::install!();

use gx_state::event::emit::{CREATE_TOKEN, attached_to, chain_of};
use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    Event, EventKind as K, SourceFlag, WRITES, cast_zone, designation, emit, facet, open_mark,
    rollback,
};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

/// Emits `e` and checks it wrote only its kind's write-set (03 verify).
fn em<J: gx_state::journal::Journal>(g: &mut St, d: &mut Dv, e: Event, pay: &[u16]) -> ObjRef {
    let before = *g;
    let r = emit::<J, (), St>(g, d, &mut (), &e, pay).unwrap();
    let t = before.touched(g);
    assert_eq!(
        t & !WRITES[e.kind as usize],
        0,
        "kind {} wrote {t:#x}",
        e.kind
    );
    r
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, to: u8, owner: u8, token: bool) -> ObjRef {
    let a = slot | if token { card << 16 } else { 0 };
    let mut e = Event::zone_move(0, a, pack_dest(to, Pos::Bottom), Cause::Create)
        .with_b(card | u32::from(owner) << 24);
    if token {
        e = e.with_flags(CREATE_TOKEN);
    }
    em::<NoJournal>(g, d, e, &[])
}

fn attach(a: ObjRef, h: ObjRef) -> Event {
    Event::new(K::Attach, 0)
        .with_a(a.to_u32())
        .with_b(h.to_u32())
}

fn cease(o: ObjRef) -> Event {
    Event::zone_move(0, o.to_u32(), pack_dest(zone::NONE, Pos::Top), Cause::Cease)
}

/// A token host with two Equipment: slots 0 (token), 1 and 2.
fn equipped_token() -> (Box<St>, Box<Dv>, [ObjRef; 3]) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(N);
    let tok = create(&mut g, &mut d, 0, 1, bf, 0, true);
    let e1 = create(&mut g, &mut d, 1, 3, bf, 0, false);
    let e2 = create(&mut g, &mut d, 2, 3, bf, 0, false);
    em::<NoJournal>(&mut g, &mut d, attach(e1, tok), &[]);
    em::<NoJournal>(&mut g, &mut d, attach(e2, tok), &[]);
    (g, d, [tok, e1, e2])
}

/// W5-1, W5-2, F9 (CR 400.7, 704.5n): a host that ceases to exist leaves
/// a canonical free slot, its attachments unlinked (each still names the
/// gone object, which resolves to nothing); their unattaching writes no
/// chain; a new object in the slot starts with an empty chain.
#[test]
fn a_ceased_host_leaves_a_clean_slot() {
    let (mut g, mut d, [tok, e1, e2]) = equipped_token();
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(&mut g, &mut d, cease(tok), &[]);
    assert_eq!(armed.disarm(), 0);
    let mut free = zone::FREE_SLOT;
    free.incarnation = g.slots[0].incarnation;
    assert!(
        g.slots[0] == free,
        "a free slot is FREE_SLOT bar its incarnation"
    );
    assert_eq!((g.slots[1].attach_next, g.slots[2].attach_next), (0, 0));
    assert_eq!(
        g.slots[1].attached,
        tok.to_u32(),
        "the stale link stays for 704.5n"
    );
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::Unattach, 0).with_a(e1.to_u32()),
        &[],
    );
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::Unattach, 0).with_a(e2.to_u32()),
        &[],
    );
    assert!(
        g.slots[0] == free,
        "unattaching from a freed host writes no chain"
    );
    let bf = zone::battlefield(N);
    let tok2 = create(&mut g, &mut d, 0, 1, bf, 0, true);
    assert_eq!(chain_of(&g.slots, 0).count(), 0);
    em::<NoJournal>(&mut g, &mut d, attach(e1, tok2), &[]);
    assert_eq!(attached_to(&g.slots, 0).collect::<Vec<_>>(), vec![1]);
    assert_eq!(chain_of(&g.slots, 0).count(), 1);
}

/// W5-1: the cease marks each attachment's `ATTACH` dirty, so `sba_cand`
/// re-tests it (704.5m to 704.5p).
#[test]
fn a_ceased_host_dirties_its_attachments() {
    let (mut g, mut d, [tok, ..]) = equipped_token();
    {
        let mut dr = gx_state::event::EmitDerived::regions(&mut *d);
        for si in 0..4 {
            dr.take_slot(si, facet::ALL);
        }
    }
    em::<NoJournal>(&mut g, &mut d, cease(tok), &[]);
    let dr = gx_state::event::EmitDerived::regions(&mut *d);
    assert_ne!(dr.dirty_slot(1) & facet::ATTACH, 0);
    assert_ne!(dr.dirty_slot(2) & facet::ATTACH, 0);
}

/// W5-2 (D6): the cease and the unattaches after it under one mark roll
/// back to the exact bytes, chain included.
#[test]
fn undo_of_a_ceased_host_is_exact() {
    let (mut g, mut d, [tok, e1, e2]) = equipped_token();
    let g0 = *g;
    let h = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    em::<Undo>(&mut g, &mut d, cease(tok), &[]);
    em::<Undo>(
        &mut g,
        &mut d,
        Event::new(K::Unattach, 0).with_a(e1.to_u32()),
        &[],
    );
    em::<Undo>(
        &mut g,
        &mut d,
        Event::new(K::Unattach, 0).with_a(e2.to_u32()),
        &[],
    );
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).unwrap();
    assert!(g.slots[..] == g0.slots[..], "slots differ after rollback");
}

/// F10 (13 "Read-sets and write-sets"; CR 903.3, 903.8): marking a
/// commander writes `DESIGNATION` only, and the tax count `CAST_TALLY`
/// only (`em` checks each against its kind's write-set).
#[test]
fn commander_rows_keep_their_write_sets() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let c = create(&mut g, &mut d, 5, 7, zone::command(N), 2, false);
    let mark = Event::new(K::Designate, 1)
        .with_a(c.to_u32())
        .with_c(u32::from(designation::COMMANDER) | 1 << 8);
    em::<NoJournal>(&mut g, &mut d, mark, &[]);
    let spell = Event::new(K::PushSpell, 1)
        .with_a(c.to_u32())
        .with_b(9)
        .with_seat(2);
    let s = em::<NoJournal>(&mut g, &mut d, spell, &[]);
    let cast = Event::new(K::CastCommitted, 1)
        .with_a(s.to_u32())
        .with_cause(cast_zone::COMMAND);
    em::<NoJournal>(&mut g, &mut d, cast, &[]);
    assert_eq!(gx_state::event::emit::commander::casts(&g.seats[2], 0), 1);
}

/// F20 (CR 305.2): a land played counts toward the seat that played it.
#[test]
fn a_land_play_charges_the_player() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let land = create(&mut g, &mut d, 3, 4, zone::exile(N), 1, false);
    let play = Event::zone_move(
        0,
        land.to_u32(),
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Play,
    )
    .with_seat(2);
    em::<NoJournal>(&mut g, &mut d, play, &[]);
    assert_eq!((g.seats[2].lands_played, g.seats[1].lands_played), (1, 0));
}

/// F21 (D20, CR 701.24, 111.7): what an object is travels with it through
/// a shuffle: a token shuffled into a library stays the token.
#[test]
fn a_shuffle_moves_token_status_with_the_card() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let lib = zone::library(0);
    create(&mut g, &mut d, 0, 11, lib, 0, false);
    let tok = create(&mut g, &mut d, 1, 12, zone::battlefield(N), 0, true);
    let mv = Event::zone_move(0, tok.to_u32(), pack_dest(lib, Pos::Bottom), Cause::Effect);
    em::<NoJournal>(&mut g, &mut d, mv, &[]);
    let base = g.slots[1].base;
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::shuffle(1, 0, 0, SourceFlag::Tape),
        &[1, 0],
    );
    let (a, b) = (g.slots[0], g.slots[1]);
    assert_eq!((a.card, b.card), (12, 11));
    assert_ne!(
        a.status & status::TOKEN,
        0,
        "the token's card carries TOKEN"
    );
    assert_eq!(b.status & status::TOKEN, 0, "the real card does not");
    assert_eq!((a.base, b.base), (base, 0));
}

/// F5 (D12, CR 508.1a, 508.1b): an attack row names layer 2's seats; a
/// creature whose store controller is the defender attacks that seat.
#[test]
fn an_attack_uses_the_rows_layer_two_seats() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(N);
    let stolen = create(&mut g, &mut d, 0, 1, bf, 1, false);
    let pw = create(&mut g, &mut d, 1, 2, bf, 0, false);
    g.slots[0].set_controller(1);
    g.slots[1].set_controller(1);
    let at_owner = Event::new(K::DeclareAttacker, 1)
        .with_a(stolen.to_u32())
        .with_b(1)
        .with_seat(0);
    em::<NoJournal>(&mut g, &mut d, at_owner, &[]);
    let pw_row = Event::new(K::DeclareAttacker, 1)
        .with_a(pw.to_u32())
        .with_b(stolen.to_u32())
        .with_seat(0)
        .with_c(3);
    // A permanent target's seat is the row's (2), not the store's (1).
    let r = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &pw_row, &[]);
    assert!(r.is_ok(), "{r:?}");
}
