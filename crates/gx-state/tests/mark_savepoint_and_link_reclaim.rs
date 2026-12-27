//! #1456 item 6 (bare savepoint undo records preserved across an inner mark
//! close), #1458 item 25 (`LinkSet` dead engine-mark reclamation past pool
//! capacity) and #1994 (dead CR 607 card-ability links are reclaimed too,
//! while one that still names a card in exile is kept).

gx_alloc::install!();

use gx_state::event::{EmitError, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::{
    Capacity, CapacityExceeded, Flat, MarkBuffer, MarkState, NoJournal, Undo, UndoRec,
};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

const CHOSEN_TYPE_LINK: u32 = 0x7F46;
const CR607_CARD_LINK: u32 = 0x0001;

/// #1456 item 6: closing an inner mark opened above an active bare savepoint
/// must not truncate the bare savepoint's undo records.
#[test]
fn closing_mark_above_bare_savepoint_preserves_bare_undo_records() {
    let mut mb = Box::new(MarkBuffer::<1024>::ZERO);
    let mut region = [0u8; 64];
    for (i, b) in region.iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(3).wrapping_add(1);
    }
    let before = region;

    let armed = gx_alloc::check::arm();
    let sp = mb.bare(40);
    let rec = UndoRec {
        region: 0,
        len: 0,
        target: 0,
        offset: 0,
        event: 1,
    };
    mb.push(rec, &region[0..8]).unwrap();
    region[0..8].fill(0xFF);
    assert_ne!(region, before);

    let h = mb.open(MarkState::default()).unwrap();
    mb.close(h).unwrap();

    let mut t = Flat {
        bytes: &mut region[..],
        stride: 0,
    };
    mb.rollback_to(sp, &mut t).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        region, before,
        "bare savepoint rollback must restore the mutation recorded before the inner mark"
    );
    assert_eq!(*mb, MarkBuffer::ZERO);
}

fn create_on_bf(g: &mut St, d: &mut Dv) -> ObjRef {
    let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    emit::<NoJournal, (), St>(
        g,
        d,
        &mut (),
        &Event::zone_move(0, 1, to, Cause::Create).with_b(10),
        &[],
    )
    .unwrap()
}

fn move_to(g: &mut St, d: &mut Dv, obj: ObjRef, dest: u8) -> ObjRef {
    let to = pack_dest(dest, Pos::Bottom);
    emit::<NoJournal, (), St>(
        g,
        d,
        &mut (),
        &Event::zone_move(0, obj.to_u32(), to, Cause::Exile),
        &[],
    )
    .unwrap()
}

/// #1458 item 25 (CR 400.7): flickering a permanent with a chosen-type mark
/// (`0x7F46`) 400 times in one turn without `TurnBegin` reclaims dead
/// engine-mark rows past the 320-row `links` pool (S/2, D-ARCH1), and rollback
/// across the 321st `LinkSet` restores the reclaimed dead row byte-equally.
#[test]
fn link_set_reclaims_dead_engine_marks_past_pool_capacity() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut obj = create_on_bf(&mut g, &mut d);
    let pool_len = g.links.len();
    assert_eq!(pool_len, 320);

    let armed = gx_alloc::check::arm();
    for i in 0..400u32 {
        let ev = Event::new(K::LinkSet, 1)
            .with_a(obj.to_u32())
            .with_b(CHOSEN_TYPE_LINK | ((i + 1) << 16));
        if i == pool_len as u32 {
            let snap = *g;
            let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
            emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap_or_else(|e| {
                panic!("LinkSet at iteration {i} should reclaim a dead engine mark: {e:?}")
            });
            rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
            assert!(
                *g == snap,
                "rollback across reclaimed LinkSet is byte-equal"
            );
        }
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[])
            .unwrap_or_else(|e| panic!("LinkSet at iteration {i} should succeed: {e:?}"));
        let exiled = move_to(&mut g, &mut d, obj, zone::exile(n4::N));
        obj = move_to(&mut g, &mut d, exiled, zone::battlefield(n4::N));
    }
    assert_eq!(armed.disarm(), 0);
}

/// A choice each of more live permanents than the pool has rows (S/2) is
/// refused, counted and with the store unchanged: no live object's choice is
/// taken for it (CR 607.2).
#[test]
fn link_set_refuses_a_live_mark_past_pool_capacity() {
    const CHOSEN_PLAYER_LINK: u32 = 0x7F90;
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let rows = g.links.len() as u32;
    let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    for slot in 1..=rows + 1 {
        let mv = Event::zone_move(0, slot, to, Cause::Create).with_b(10);
        let o = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mv, &[]).unwrap();
        let ev = Event::new(K::LinkSet, 1)
            .with_a(o.to_u32())
            .with_b(CHOSEN_PLAYER_LINK | (slot % 4) << 16);
        let snap = *g;
        let r = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]);
        assert_eq!(r.is_ok(), slot <= rows, "mark {slot}: {r:?}");
        if slot > rows {
            assert!(*g == snap, "a refused mark changes nothing");
        }
    }
}

/// A row of a paid object (`PAID_OBJECT_LINK`) gives way to any other record that finds the pool full:
/// one of a dead owner first, then what is remembered of a token that is gone (`GONE_LINKS`), then one of
/// a live owner, and only then a dead engine mark.
#[test]
fn link_set_takes_a_paid_objects_row_before_a_dead_mark() {
    use gx_state::event::emit::{GONE_LINKS, PAID_OBJECT_LINK};
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let obj = create_on_bf(&mut g, &mut d);
    let (live, dead) = (obj.to_u32(), obj.to_u32() + (1 << 16));
    for (i, l) in g.links.iter_mut().enumerate() {
        (l.owner, l.link, l.value) = (dead, 0x7F80, i as u16);
    }
    g.links_free.fill(0);
    (g.links[5].owner, g.links[5].link) = (live, PAID_OBJECT_LINK);
    g.links[9].link = PAID_OBJECT_LINK;
    (g.links[7].link, g.links[8].link) = GONE_LINKS;
    for (n, want) in [(1u32, 9usize), (2, 7), (3, 8), (4, 5), (5, 0)] {
        let ev = Event::new(K::LinkSet, 1)
            .with_a(live)
            .with_b((CHOSEN_TYPE_LINK + n) | n << 16);
        let snap = *g;
        let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
        let more = ev.with_b((CHOSEN_TYPE_LINK + 100 + n) | n << 16);
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        emit::<Undo, (), St>(&mut g, &mut d, &mut (), &more, &[]).unwrap();
        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
        assert!(*g == snap, "review: rollback of taken rows, record {n}");
        let before = g.links;
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        let changed: Vec<_> = (0..before.len())
            .filter(|&i| g.links[i] != before[i])
            .collect();
        assert_eq!(changed, [want], "record {n}");
    }
}

/// The row that names a token by its tag goes before what is remembered of that token, so the tag never
/// comes to mean a later token (CR 400.7, 609.7a). What is remembered of any other token goes first.
#[test]
fn link_set_forgets_a_token_that_paid_after_the_row_that_names_it() {
    use gx_state::event::emit::{GONE_LINKS, PAID_OBJECT_LINK};
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let obj = create_on_bf(&mut g, &mut d);
    let (paid, other) = (obj.to_u32() + (1 << 16), obj.to_u32() + (2 << 16));
    for (i, l) in g.links.iter_mut().enumerate() {
        (l.owner, l.link, l.value) = (obj.to_u32(), 0x7F80, i as u16);
    }
    g.links_free.fill(0);
    let tag = tag(ObjRef::from_u32(paid)) as u16;
    for (i, owner, link, value) in [
        (3, paid, GONE_LINKS.0, 0),
        (4, paid, GONE_LINKS.1, 0),
        (5, obj.to_u32(), PAID_OBJECT_LINK, tag ^ 1),
        (6, obj.to_u32(), PAID_OBJECT_LINK, tag),
        (7, other, GONE_LINKS.0, 0),
        (8, other, GONE_LINKS.1, 0),
    ] {
        (g.links[i].owner, g.links[i].link, g.links[i].value) = (owner, link, value);
    }
    for (n, want) in [(1u32, 7usize), (2, 8), (3, 6), (4, 3), (5, 4), (6, 5)] {
        let ev = Event::new(K::LinkSet, 1)
            .with_a(obj.to_u32())
            .with_b((CHOSEN_TYPE_LINK + n) | n << 16);
        let before = g.links;
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        let changed: Vec<_> = (0..before.len())
            .filter(|&i| g.links[i] != before[i])
            .collect();
        assert_eq!(changed, [want], "record {n}");
    }
}

/// The 16-bit tag a link record's `value` holds for `o`: its slot and the
/// low four bits of its incarnation (`gx_core::trigger::link::tag`).
fn tag(o: ObjRef) -> u32 {
    u32::from((o.slot & 0x0FFF) | ((o.incarnation & 0x000F) << 12))
}

/// #1994 (CR 400.7, 607.2a): a CR 607 card-ability link (`link < 0x0100`)
/// whose owner no longer resolves, and whose tag names no card in exile, can
/// never be read again: no source finds a card through it. A full `links`
/// pool of them is reclaimed like dead engine marks, and rollback across the
/// reclaiming `LinkSet` restores the dead row byte-equally.
#[test]
fn link_set_reclaims_dead_cr607_card_links_past_pool_capacity() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut obj = create_on_bf(&mut g, &mut d);
    let pool_len = g.links.len();

    let armed = gx_alloc::check::arm();
    for i in 0..400u32 {
        let ev = Event::new(K::LinkSet, 1)
            .with_a(obj.to_u32())
            .with_b(CR607_CARD_LINK | ((i + 1) << 16));
        if i == pool_len as u32 {
            let snap = *g;
            let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
            emit::<Undo, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap_or_else(|e| {
                panic!("LinkSet at iteration {i} should reclaim a dead card link: {e:?}")
            });
            rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
            assert!(
                *g == snap,
                "rollback across reclaimed LinkSet is byte-equal"
            );
        }
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[])
            .unwrap_or_else(|e| panic!("LinkSet at iteration {i} should succeed: {e:?}"));
        let exiled = move_to(&mut g, &mut d, obj, zone::exile(n4::N));
        obj = move_to(&mut g, &mut d, exiled, zone::battlefield(n4::N));
    }
    assert_eq!(armed.disarm(), 0);
}

/// #1994 (CR 607.2a, 610.3): a card link whose owner (a hideaway source) has
/// left but whose tag still names the card it exiled is kept: an ability of
/// that departed source still on the stack reads it. A full pool of them
/// still fails with `Capacity::Links`.
#[test]
fn link_set_keeps_dead_owner_card_links_whose_card_is_still_exiled() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut obj = create_on_bf(&mut g, &mut d);
    let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let card = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 2, to, Cause::Create).with_b(11),
        &[],
    )
    .unwrap();
    let hidden = move_to(&mut g, &mut d, card, zone::exile(n4::N));
    let pool_len = g.links.len();

    let armed = gx_alloc::check::arm();
    for _ in 0..pool_len {
        let ev = Event::new(K::LinkSet, 1)
            .with_a(obj.to_u32())
            .with_b(CR607_CARD_LINK | (tag(hidden) << 16));
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        let exiled = move_to(&mut g, &mut d, obj, zone::exile(n4::N));
        obj = move_to(&mut g, &mut d, exiled, zone::battlefield(n4::N));
    }

    let overflow = Event::new(K::LinkSet, 1)
        .with_a(obj.to_u32())
        .with_b(CHOSEN_TYPE_LINK | (1 << 16));
    let err = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &overflow, &[]);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        err,
        Err(EmitError::Capacity(CapacityExceeded {
            what: Capacity::Links,
            need: 1,
            free: 0,
        })),
        "a full pool of card links that still name an exiled card fails with Capacity::Links"
    );
}
