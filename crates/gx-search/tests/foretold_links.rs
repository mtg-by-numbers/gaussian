//! A world a search deals keeps the public records of a face-down exiled card
//! (CR 702.143a, 702.143b, 406.3): a foretold card of seat 1 and one of seat 3,
//! searched from seat 0 and from seat 1. Which card lies face down is hidden;
//! that it was foretold, by whom and in which turn is not, so the value stays
//! and only its owner may cast it, on a later turn. A record that names a card
//! (CR 702.106b) is blanked.

gx_alloc::install!();

use gx_core::marks::link;
use gx_search::determinise::Redeal;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::seat_view;

const N: usize = 4;

/// The value of a `FORETOLD` row (`origin::foretell::value`).
fn foretold(seat: u8, turn: u32) -> u16 {
    u16::from(seat) | (turn as u16) << 3
}

/// Whether `seat` is offered the cast of a card with `row` in turn `turn`
/// (`origin::foretell::later`).
fn offered(row: u16, seat: u8, turn: u32) -> bool {
    (row & 7) as u8 == seat && u32::from(row >> 3) != turn
}

fn row(g: &mut St, id: u16, owner: u32) -> u16 {
    g.regions()
        .links
        .iter()
        .find(|l| l.link == id && l.owner == owner)
        .map(|l| l.value)
        .expect("row")
}

#[test]
fn a_dealt_world_keeps_a_foretold_record() {
    let turn = 5;
    for searcher in [0u8, 1] {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        let mut owned = [0u32; 2];
        for (i, owner) in [1u8, 3].into_iter().enumerate() {
            let to = pack_dest(zone::exile(N), Pos::Top);
            let mv = Event::zone_move(1, 10 + i as u32, to, Cause::Create)
                .with_b(7 | u32::from(owner) << 24);
            let o = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mv, &[]).unwrap();
            let s = &mut g.slots[usize::from(o.slot)];
            s.status |= zone::status::FACE_DOWN;
            s.known = 1 << owner;
            let v = u32::from(foretold(owner, turn - 1));
            for (id, v) in [(link::FORETOLD, v), (link::CHOSEN_WORD, 0x55)] {
                let ev = Event::new(K::LinkSet, 1)
                    .with_a(o.to_u32())
                    .with_b(u32::from(id) | v << 16);
                emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
            }
            owned[i] = o.to_u32();
        }
        let slots = g.slots;
        let mut copy = g.links;
        seat_view::redact_links(&mut copy, (&slots, &g.seat_facts), searcher, N);
        let mut re = Redeal::new();
        let blanked = re.blank_hidden_links(&mut g, searcher);
        assert!(blanked > 0, "the named card of a hidden object is blanked");
        for (i, owner) in [1u8, 3].into_iter().enumerate() {
            let v = row(&mut g, link::FORETOLD, owned[i]);
            assert_eq!(v, foretold(owner, turn - 1), "searched from seat {searcher}");
            for seat in 0..N as u8 {
                assert_eq!(offered(v, seat, turn), seat == owner, "seat {seat}");
                assert!(!offered(v, seat, turn - 1), "not in the turn it was foretold in");
            }
            assert_eq!(row(&mut g, link::CHOSEN_WORD, owned[i]), if seen(&slots, owned[i], searcher) { 0x55 } else { 0 });
        }
        // The redacted copy holds what the dealt world holds.
        assert_eq!(copy, g.links);
    }
}

fn seen(slots: &[gx_state::store::d01_store_identity_zones::Slot], o: u32, seat: u8) -> bool {
    seat_view::sees_at(slots, usize::from(o as u16), seat, N)
}
