//! `Attach`, `Unattach` and `ControlChange` folds: the attached-to link and
//! its reverse chain, kept by the folds and restored by rollback (CR 701.3,
//! 704.5m, 613.1b, 302.6, 506.4; docs/hld/01 "Records", 03 status group; D4, D6).

gx_alloc::install!();

use gx_state::event::emit::{attached_to, chain_of};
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
