//! A linked-ability row written after a pull (CR 607.2a) is read at the next.

use super::*;

/// CR 607.2a: the row that links an exiled card to its source is written after
/// the card moved, here with a pull between the two. The next pull reads it,
/// whether or not anything else changes, and so does one after a rollback.
#[test]
fn a_card_linked_after_a_pull_is_read_at_the_next() {
    let mut w = World::new();
    w.create(0, 0, KEEPER);
    w.create(0, 1, HOST);
    w.create(0, 2, BYSTANDER);
    assert_eq!(w.pt(0), (1, 1), "nothing exiled");
    let o = w.obj(1);
    let exile = pack_dest(zone::exile(N), Pos::Top);
    w.em(Event::zone_move(0, o, exile, Cause::Exile));
    assert_eq!(w.pt(0), (1, 1), "no row yet");
    let (card, keeper) = (w.obj(1), w.obj(0));
    let h = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
    w.marked = true;
    // The tag: the slot, and the low four incarnation bits over it.
    let tag = (keeper & 0x0FFF) | ((keeper >> 16 & 0xF) << 12);
    w.em(Event::new(EventKind::LinkSet, 0)
        .with_a(card)
        .with_b(1 | (tag << 16)));
    assert_eq!(w.pt(0), (3, 3), "the row is read");
    assert_eq!(w.chars(0), (false, (3, 3)), "read once");
    // A row of another kind, owned by a permanent: no condition reads it.
    let other = w.obj(2);
    w.em(Event::new(EventKind::LinkSet, 0)
        .with_a(other)
        .with_b(0x8001));
    assert_eq!(w.chars(0), (false, (3, 3)), "a mark of another kind");
    w.marked = false;
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), h, &mut [], &[]).expect("rollback");
    let (g, d) = (&*w.g, &mut *w.d);
    derive::pull(g, d, &w.p, &mut *w.w, ViewId::ReplIndex).expect("repl_index");
    assert_eq!(w.pt(0), (1, 1), "the row is gone again");
}
