//! `Attach`, `Unattach` and `ControlChange` folds: the attached-to link and
//! its reverse chain, kept by the folds and restored by rollback (CR 701.3,
//! 704.5m, 613.1b, 302.6, 506.4; docs/hld/01 "Records", 03 status group; D4, D6).

gx_alloc::install!();

use gx_state::event::emit::{PLAYER_HOST, attached_to, chain_of, host_seat, player_host};
use gx_state::event::EmitStore;
use gx_state::event::verify::StoreFacets;
use gx_state::event::{Event, EventKind as K, WRITES, emit, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;

fn ev<J: gx_state::journal::Journal>(g: &mut St, d: &mut Dv, e: Event) -> ObjRef {
    let before = *g;
    let r = emit::<J, (), St>(g, d, &mut (), &e, &[]).unwrap();
    let t = before.touched(g);
    assert_eq!(
        t & !WRITES[e.kind as usize],
        0,
        "kind {} wrote {t:#x}",
        e.kind
    );
    r
}

/// Three permanents of seat 0 on the battlefield: slots 0, 1, 2.
fn board() -> (Box<St>, Box<Dv>, [ObjRef; 3]) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(3));
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(4);
    let mut o = [ObjRef::NONE; 3];
    for (i, r) in o.iter_mut().enumerate() {
        let e = Event::zone_move(0, i as u32, pack_dest(bf, Pos::Top), Cause::Create).with_b(1);
        *r = ev::<NoJournal>(&mut g, &mut d, e);
    }
    (g, d, o)
}

fn attach(a: ObjRef, h: ObjRef) -> Event {
    Event::new(K::Attach, 0)
        .with_a(a.to_u32())
        .with_b(h.to_u32())
}

fn hosts(g: &St, h: usize) -> Vec<usize> {
    attached_to(&g.slots, h).collect()
}

/// CR 701.3a, 613.7e: attaching links both ways and stamps the attachment;
/// a second attachment joins the chain; unattaching (701.3d) leaves it.
#[test]
fn attach_links_both_ways() {
    let (mut g, mut d, [h, a, b]) = board();
    let ts = g.slots[1].timestamp;
    let armed = gx_alloc::check::arm();
    ev::<NoJournal>(&mut g, &mut d, attach(a, h));
    ev::<NoJournal>(&mut g, &mut d, attach(b, h));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.slots[1].attached, h.to_u32());
    assert!(g.slots[1].timestamp > ts);
    assert_eq!(hosts(&g, 0), vec![2, 1]);
    ev::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::Unattach, 0).with_a(a.to_u32()),
    );
    assert_eq!(g.slots[1].attached, ObjRef::NONE.to_u32());
    assert_eq!(hosts(&g, 0), vec![2]);
    // Moving an attachment to another host leaves the first (701.3a).
    ev::<NoJournal>(&mut g, &mut d, attach(b, a));
    assert!(hosts(&g, 0).is_empty());
    assert_eq!(hosts(&g, 1), vec![2]);
    // Attaching to itself is refused and changes nothing.
    let before = *g;
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &attach(a, a), &[]).is_err());
    assert!(before == *g);
}

/// CR 400.7, 704.5m: a host that moves leaves its attachment in its slot's
/// chain with a stale link; the attachment's own move takes it out.
#[test]
fn zone_moves_keep_the_chain_consistent() {
    let (mut g, mut d, [h, a, _]) = board();
    ev::<NoJournal>(&mut g, &mut d, attach(a, h));
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    ev::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(0, h.to_u32(), gy, Cause::Destroy),
    );
    assert!(hosts(&g, 0).is_empty(), "the link is stale");
    assert_eq!(chain_of(&g.slots, 0).collect::<Vec<_>>(), vec![1]);
    ev::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(0, a.to_u32(), gy, Cause::Sba),
    );
    assert_eq!(chain_of(&g.slots, 0).count(), 0);
    assert_eq!(g.slots[1].attached, ObjRef::NONE.to_u32());
}

/// D6: rollback restores the link, the chain and the timestamp counter.
#[test]
fn rollback_restores_links() {
    let (mut g, mut d, [h, a, b]) = board();
    ev::<NoJournal>(&mut g, &mut d, attach(a, h));
    let before = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    ev::<Undo>(&mut g, &mut d, attach(b, h));
    ev::<Undo>(
        &mut g,
        &mut d,
        Event::new(K::Unattach, 0).with_a(a.to_u32()),
    );
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    ev::<Undo>(
        &mut g,
        &mut d,
        Event::zone_move(0, b.to_u32(), gy, Cause::Sba),
    );
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    for i in 0..4 {
        assert_eq!(
            gx_state::event::bytes::slot_to_bytes(&before.slots[i]),
            gx_state::event::bytes::slot_to_bytes(&g.slots[i]),
            "slot {i}"
        );
    }
    assert_eq!(before.header.next_ts, g.header.next_ts);
    assert!(before == *g, "rollback restored every byte");
    assert_eq!(hosts(&g, 0), vec![1]);
}

/// CR 613.1b, 302.6, 506.4: the store controller follows layer 2; the
/// permanent is sick for its new controller once a turn is under way.
#[test]
fn control_change_moves_the_controller() {
    let (mut g, mut d, [h, _, _]) = board();
    let e = Event::new(K::ControlChange, 0)
        .with_a(h.to_u32())
        .with_seat(2);
    ev::<NoJournal>(&mut g, &mut d, e);
    assert_eq!(g.slots[0].controller(), 2);
    assert_eq!(g.slots[0].status & status::SICK, 0, "no turn has begun");
    g.turn_plan.turn_no = 1;
    let e = Event::new(K::ControlChange, 0)
        .with_a(h.to_u32())
        .with_seat(1);
    ev::<NoJournal>(&mut g, &mut d, e);
    assert_eq!(g.slots[0].controller(), 1);
    assert_ne!(g.slots[0].status & status::SICK, 0);
}

/// CR 302.6, 702.26d: with the facts bit a permanent goes back to its base controller as
/// theirs since their turn began; to any other player it is new, and so without the bit.
#[test]
fn a_control_change_back_to_the_base_reads_the_held_while_out_bit() {
    let sick = |marked: bool, to: u8| {
        let (mut g, mut d, [h, _, _]) = board();
        g.turn_plan.turn_no = 1;
        let change = |seat| {
            Event::new(K::ControlChange, 0)
                .with_a(h.to_u32())
                .with_seat(seat)
        };
        ev::<NoJournal>(&mut g, &mut d, change(2));
        assert_ne!(g.slots[0].status & status::SICK, 0);
        if marked {
            let id = gx_state::facts::id::HELD_WHILE_OUT;
            let mark = Event::new(K::Designate, 0)
                .with_a(h.to_u32())
                .with_c(u32::from(id));
            ev::<NoJournal>(&mut g, &mut d, mark);
        }
        ev::<NoJournal>(&mut g, &mut d, change(to));
        assert_eq!(g.slots[0].controller(), to);
        g.slots[0].status & status::SICK != 0
    };
    assert!(!sick(true, 0), "marked, back to the base");
    assert!(sick(false, 0), "not marked");
    assert!(sick(true, 1), "marked, to another player");
}

/// CR 701.3a, 613.7e: a player is a host. The link holds the seat value, the
/// attachment takes a new timestamp, and no slot's chain is written.
#[test]
fn a_player_can_be_the_host() {
    let (mut g, mut d, [h, a, _]) = board();
    let ts = g.slots[1].timestamp;
    let before_chain = (g.slots[0].attach_head, g.slots[1].attach_next);
    let armed = gx_alloc::check::arm();
    ev::<NoJournal>(&mut g, &mut d, attach(a, player_host(2)));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.slots[1].attached, player_host(2).to_u32());
    assert_eq!(host_seat(g.slots[1].attached), Some(2));
    assert!(g.slots[1].timestamp > ts, "a new timestamp");
    assert_eq!((g.slots[0].attach_head, g.slots[1].attach_next), before_chain);
    assert!(hosts(&g, 0).is_empty());
    // Moving the attachment to an object host leaves the player (701.3a).
    ev::<NoJournal>(&mut g, &mut d, attach(a, h));
    assert_eq!(hosts(&g, 0), vec![1]);
    assert_eq!(host_seat(g.slots[1].attached), None);
    // And back: the chain loses it.
    ev::<NoJournal>(&mut g, &mut d, attach(a, player_host(1)));
    assert!(hosts(&g, 0).is_empty());
    assert_eq!(chain_of(&g.slots, 0).count(), 0);
    // Unattaching clears the link (701.3d).
    ev::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::Unattach, 0).with_a(a.to_u32()),
    );
    assert_eq!(g.slots[1].attached, ObjRef::NONE.to_u32());
}

/// CR 400.7, D20: the attachment's own zone move clears a player host.
#[test]
fn a_zone_move_clears_a_player_host() {
    let (mut g, mut d, [_, a, _]) = board();
    ev::<NoJournal>(&mut g, &mut d, attach(a, player_host(3)));
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    ev::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(0, a.to_u32(), gy, Cause::Sba),
    );
    assert_eq!(g.slots[1].attached, ObjRef::NONE.to_u32());
}

/// D6: rollback to the mark restores the host, the timestamp and every byte.
#[test]
fn rollback_restores_a_player_host() {
    let (mut g, mut d, [h, a, _]) = board();
    ev::<NoJournal>(&mut g, &mut d, attach(a, h));
    let before = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    ev::<Undo>(&mut g, &mut d, attach(a, player_host(1)));
    assert_eq!(host_seat(g.slots[1].attached), Some(1));
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(before == *g, "rollback restored every byte");
    assert_eq!(hosts(&g, 0), vec![1]);
    // The other way: from a player host back to none.
    ev::<NoJournal>(&mut g, &mut d, attach(a, player_host(0)));
    let before = *g;
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    ev::<Undo>(
        &mut g,
        &mut d,
        Event::new(K::Unattach, 0).with_a(a.to_u32()),
    );
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(before == *g);
    assert_eq!(host_seat(g.slots[1].attached), Some(0));
}

/// CR 400.7, 800.4a: a player-host value never resolves to an object, a seat
/// that does not exist or has left is no host, and a seat number alone or an
/// object link is not a player host.
#[test]
fn a_stale_player_value_never_resolves() {
    let (mut g, mut d, [_, a, _]) = board();
    for seat in 0..8u8 {
        assert_eq!(
            gx_state::store::resolve(&g.slots, player_host(seat)),
            None,
            "seat {seat}"
        );
    }
    assert_eq!(host_seat(2), None, "a seat number is an operand, not a host");
    assert_eq!(host_seat(ObjRef::NONE.to_u32()), None);
    assert_eq!(host_seat(a.to_u32()), None);
    let hit = ObjRef { slot: PLAYER_HOST, incarnation: 1 };
    assert_eq!(host_seat(hit.to_u32()), None, "incarnation 0 only");
    // A seat past the game's seats is refused and changes nothing.
    let before = *g;
    let bad = attach(a, player_host(5));
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &bad, &[]).is_err());
    assert!(before == *g);
    // A seat that left (800.4a) is refused, and a staged row naming it drops.
    ev::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::SeatLeaves, 0).with_b(1 << 2).with_cause(0),
    );
    let row = attach(a, player_host(2));
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &row, &[]).is_err());
    assert!(g.slots[1].attached == ObjRef::NONE.to_u32());
    assert!(!g.regions().operands_resolve(&row, None));
    // A live seat resolves; so does an object host.
    let ok = attach(a, player_host(1));
    assert!(g.regions().operands_resolve(&ok, None));
}
