//! `Program::has_entry_sizes`: a chosen size (CR 208.2b, 614.12a) is read only in
//! a program whose entries list sizes. A layer walk asks the entry of no card
//! when none does, though a link row is live, and still gives the chosen size
//! when one does.

gx_alloc::install!();

use core::cell::Cell;

use gx_compile::layout::types::CREATURE;
use gx_prog::enter::Entry;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::{self, chosen::CHOSEN_SIZE_LINK};
use gx_view::derive::{self, Buffer, ViewId};

/// Card 1 is a 2/2 creature that may enter as a 1/1 or a 5/5 when `sizes`.
struct Book {
    sizes: bool,
    asked: Cell<u32>,
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            ..Face::default()
        }
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn has_entry_sizes(&self) -> bool {
        self.sizes
    }
    fn entry(&self, _: u16, _: u8) -> Entry {
        self.asked.set(self.asked.get() + 1);
        let sizes = if self.sizes {
            [Some((1, 1)), Some((5, 5))]
        } else {
            [None; 2]
        };
        Entry {
            sizes,
            ..Entry::NONE
        }
    }
}

/// The power of the second of three permanents, which chose its second size, and
/// the entries a refresh from zero asked for.
fn walk(sizes: bool) -> (i16, u32) {
    let (mut g, mut d) = (Box::new(n4::Store::EMPTY), Box::new(n4::Derived::ZERO));
    let mut w = Box::new(Scratch::ZERO);
    let p = Book {
        sizes,
        asked: Cell::new(0),
    };
    let mut em = |g: &mut n4::Store, ev: Event| {
        emit::<NoJournal, (), _>(g, &mut *d, &mut (), &ev, &[]).expect("emit");
    };
    for slot in 0..3 {
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        em(&mut g, Event::zone_move(0, slot, to, Cause::Create).with_b(1));
    }
    let who = gx_state::store::ObjRef {
        slot: 1,
        incarnation: g.slots[1].incarnation,
    };
    let choice = u32::from(CHOSEN_SIZE_LINK) | 1 << 16;
    let link = Event::new(K::LinkSet, 0).with_a(who.to_u32());
    em(&mut g, link.with_b(choice));
    derive::pull(&*g, &mut *d, &p, &mut *w, ViewId::Chars).expect("chars");
    (chars::power(&d.view(), 1).unwrap(), p.asked.get())
}

#[test]
fn no_entry_is_asked_when_no_card_lists_sizes() {
    assert_eq!(walk(false), (2, 0));
    let (power, asked) = walk(true);
    assert_eq!(power, 5, "the size it chose");
    assert!(asked > 0);
}
