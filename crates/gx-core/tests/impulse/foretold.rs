//! A foretold card of another seat in a redacted copy of the store, which is
//! what a search's dealt world holds of a hidden link (CR 702.143a, 702.143b,
//! 406.3): the record's seat and turn stay, so its owner alone is offered the
//! cast, on a later turn; a record that names a card is blanked.

use super::super::*;

/// The foretold mark's id and the foretell cost of the stand-in card.
const FORETOLD: u16 = link::FORETOLD;

impl World {
    /// The turn number.
    fn turn(&mut self) -> u32 {
        gx_state::event::EmitStore::regions(&mut *self.g)
            .turn_plan
            .turn_no
    }

    /// A face-down card of `owner` in exile, foretold `ago` turns back, known
    /// to its owner alone.
    fn foretold(&mut self, owner: u8, ago: u32) -> ObjRef {
        let o = self.put(FLASH, owner, zone::exile(4), Pos::Top);
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.status |= zone::status::FACE_DOWN;
        s.known = 1 << owner;
        let turn = self.turn().wrapping_sub(ago);
        let v = u32::from(owner) | (turn & 0x1FFF) << 3;
        self.emit(
            Event::new(K::LinkSet, 0)
                .with_a(o.to_u32())
                .with_b(u32::from(FORETOLD) | v << 16),
        );
        o
    }

    /// The links as `seat` sees them: every hidden owner's record redacted, as
    /// a search's dealt world and a seat view hold them.
    fn redact(&mut self, seat: u8) {
        let slots = self.g.slots;
        gx_view::seat_view::redact_links(&mut self.g.links, (&slots, &self.g.seat_facts), seat, 4);
    }
}

fn row(w: &World, o: ObjRef, id: u16) -> Option<u16> {
    w.g.links
        .iter()
        .find(|l| l.link == id && l.owner == o.to_u32())
        .map(|l| l.value)
}

/// Seats 1 and 3 each hold a foretold card, foretold a turn ago. Seen from
/// seat 0 or 1, the real game and the redacted one offer the same casts: its
/// owner is offered its own and no seat another's.
#[test]
fn a_foretold_card_is_cast_by_its_owner_in_a_redacted_copy() {
    for seen in [0u8, 1] {
        let mut w = World::new();
        w.main1();
        let a = w.foretold(1, 1);
        let b = w.foretold(3, 1);
        for s in 0..4 {
            w.mana(s, 3);
        }
        let real: Vec<_> = (0..4).map(|s| w.casts(s)).collect();
        let want = |o: ObjRef| code(class::CAST, cast::operand(o.slot, 1, EXILE_PERMIT));
        assert_eq!(real[1], [want(a)]);
        assert_eq!(real[3], [want(b)]);
        assert!(real[0].is_empty() && real[2].is_empty());
        w.redact(seen);
        assert_eq!(row(&w, a, FORETOLD), Some((1 | (w.turn() - 1) << 3) as u16));
        let redacted: Vec<_> = (0..4).map(|s| w.casts(s)).collect();
        assert_eq!(redacted, real, "searched from seat {seen}");
    }
}

/// The turn it was foretold in is not a turn it may be cast in (CR 702.143a),
/// in a redacted copy too; and no other seat is offered it then either.
#[test]
fn a_foretold_card_is_not_cast_in_its_own_turn_in_a_redacted_copy() {
    let mut w = World::new();
    w.main1();
    w.foretold(1, 0);
    for s in 0..4 {
        w.mana(s, 3);
    }
    w.redact(0);
    for s in 0..4 {
        assert!(w.casts(s).is_empty(), "seat {s}");
    }
}

/// A record that names a card stays blank: a chosen word on a face-down card.
#[test]
fn a_record_that_names_a_card_is_still_blank() {
    let mut w = World::new();
    w.main1();
    let o = w.foretold(1, 1);
    w.emit(
        Event::new(K::LinkSet, 0)
            .with_a(o.to_u32())
            .with_b(u32::from(link::CHOSEN_WORD) | 0x55 << 16),
    );
    assert_eq!(row(&w, o, link::CHOSEN_WORD), Some(0x55));
    w.redact(0);
    assert_eq!(row(&w, o, link::CHOSEN_WORD), Some(0));
    assert!(row(&w, o, FORETOLD).is_some_and(|v| v != 0));
}
