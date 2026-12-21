//! Rows that move with their cards (06 "Incremental behaviour",
//! `chars::adopt`): after a redeal swaps two hidden slots' cards, `chars`
//! adopts the root's row of each card instead of re-deriving it, and every
//! view equals a rebuild from a zeroed `derived`; and each clause of the guard
//! that keeps a row from moving is tested on its own side (CR 400.2, 613.1,
//! 604.3, 611.2c).
//!
//! The cards: 1 and 3 are vanilla creatures, 2 has a CDA that works in every
//! zone (604.3), as card 4 of `incremental_oracle.rs`, whose store and pull
//! helpers this file repeats.

gx_alloc::install!();

use gx_state::event::emit::{self, EmitDerived};
use gx_state::event::{Event, facet};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Op, Part, Program, Static, layer, zone_bit};
use gx_view::chars;
use gx_view::chars::adopt;
use gx_view::derive::{self, Buffer, ViewId};

use gx_compile::layout::types::CREATURE;

const CDA: [Static; 1] = [Static {
    routine: 4,
    parts: 1,
    zones: zone_bit::ALL,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == 2 { &CDA } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 4 && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7A,
            op: Op::SetPt,
            arg: 0,
            p: 5,
            t: 5,
            from_regs: false,
            cda: true,
            filter: gx_view::ce::part::Filter::SELF,
        })
    }
}

/// A store and its `derived` after `cards` (card, zone) were created, all
/// views pulled.
struct Board {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
}

fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
        derive::pull(g, d, &Prog, w, v).expect("built");
    }
}

impl Board {
    fn new(cards: &[(u32, u8)]) -> Self {
        let mut b = Board {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
        };
        for (i, &(card, z)) in cards.iter().enumerate() {
            let seat = u32::from(z) / 3;
            let ev = Event::zone_move(0, i as u32, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(card | seat << 24);
            emit::emit::<NoJournal, (), St>(&mut b.g, &mut b.d, &mut (), &ev, &[]).expect("emit");
        }
        b.pull();
        b
    }

    fn pull(&mut self) {
        pull_all(&self.g, &mut self.d, &mut self.w);
    }

    fn row(&self, slot: usize) -> ChEntry {
        chars::get(&self.d.view(), slot).expect("row")
    }

    /// Every view's bytes against a rebuild from zero, `gen` and `changed`
    /// aside (they count this buffer's history, 06 "Data").
    fn equals_rebuild(&mut self) -> bool {
        self.pull();
        let mut full = Box::new(Dv::ZERO);
        pull_all(&self.g, &mut full, &mut self.w);
        let (va, vb) = (self.d.view(), full.view());
        let rows = (0..S).all(|s| {
            let (mut x, mut y) = (chars::get(&va, s).unwrap(), chars::get(&vb, s).unwrap());
            (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
            x == y
        });
        rows && self.d.ce_entries == full.ce_entries
            && self.d.ce_orders == full.ce_orders
            && self.d.trig_index == full.trig_index
            && self.d.repl_index == full.repl_index
            && self.d.sba_cand == full.sba_cand
    }

    fn pinned(&mut self) -> Option<[u32; adopt::WORDS]> {
        let mut p = [0u32; adopt::WORDS];
        adopt::pinned(&*self.g, &mut *self.d, &mut p, &mut [0; adopt::WORDS]).then_some(p)
    }

    fn moves(&self, p: &[u32], src: usize, dst: usize) -> bool {
        adopt::row_moves(&*self.g, p, src, dst)
    }

    /// The redeal's write: the two slots swap their cards.
    fn swap_cards(&mut self, a: usize, b: usize) {
        let (x, y) = (self.g.slots[a], self.g.slots[b]);
        for (at, from) in [(a, y), (b, x)] {
            let s = &mut self.g.slots[at];
            (s.card, s.face, s.base, s.cmdr) = (from.card, from.face, from.base, from.cmdr);
        }
    }
}

fn lib(seat: u8) -> u8 {
    zone::library(seat as usize)
}

#[test]
fn a_row_moves_within_a_library() {
    let mut b = Board::new(&[(1, lib(0)), (3, lib(0)), (1, lib(1))]);
    let p = b.pinned().expect("chars is fresh");
    assert!(b.moves(&p, 0, 1) && b.moves(&p, 1, 0));
    let root = Box::new(*b.d);
    let (g0, g1) = (b.row(0).r#gen, b.row(1).r#gen);
    b.swap_cards(0, 1);
    let moved = adopt::adopt_row(&root.view(), &mut b.d.parts(), 1, 0);
    let moved = adopt::adopt_row(&root.view(), &mut b.d.parts(), 0, 1) | moved;
    assert!(moved);
    adopt::adopted(&mut *b.d, moved);
    assert_eq!(b.row(0).r#gen, g0 + 1);
    assert_eq!(b.row(1).r#gen, g1 + 1);
    assert!(b.equals_rebuild());
}

#[test]
fn hand_and_library_rows_do_not_move() {
    let mut b = Board::new(&[(1, lib(0)), (3, zone::hand(0)), (1, lib(1))]);
    let p = b.pinned().expect("fresh");
    assert!(!b.moves(&p, 0, 1) && !b.moves(&p, 1, 0));
    // Two hand slots do move, as two library slots do.
    let mut b = Board::new(&[(1, zone::hand(0)), (3, zone::hand(0))]);
    let p = b.pinned().expect("fresh");
    assert!(b.moves(&p, 0, 1));
}

/// A card whose own ability sets its size is no pin: its `ce` entry goes with
/// it (`ce::relocate`), so it is named as a rider.
#[test]
fn a_cda_card_rides() {
    let mut b = Board::new(&[(2, lib(0)), (1, lib(0)), (3, lib(0))]);
    let (mut p, mut riders) = ([0; adopt::WORDS], [0; adopt::WORDS]);
    assert!(adopt::pinned(&*b.g, &mut *b.d, &mut p, &mut riders));
    assert_eq!((p[0] & 0b111, riders[0]), (0, 1));
    assert!(b.moves(&p, 0, 1) && b.moves(&p, 1, 0) && b.moves(&p, 1, 2));
}

#[test]
fn a_dirty_or_owed_slot_does_not_move() {
    let mut b = Board::new(&[(1, lib(0)), (3, lib(0)), (1, lib(0))]);
    let p = b.pinned().expect("fresh");
    assert!(b.moves(&p, 0, 1));
    b.d.regions().set_dirty_slot(0, facet::ZONE);
    let p = b.pinned().expect("fresh");
    assert!(!b.moves(&p, 0, 1) && !b.moves(&p, 1, 0));
    assert!(b.moves(&p, 1, 2));
    let mut b = Board::new(&[(1, lib(0)), (3, lib(0))]);
    b.d.regions().set_owed(0, 1);
    let p = b.pinned().expect("fresh");
    assert!(!b.moves(&p, 0, 1) && !b.moves(&p, 1, 0));
}

#[test]
fn a_slot_with_counters_does_not_move() {
    let mut b = Board::new(&[(1, lib(0)), (3, lib(0)), (1, lib(0))]);
    let p = b.pinned().expect("fresh");
    b.g.slots[0].counters_0 = 1 << 24 | 1;
    assert!(!b.moves(&p, 0, 1) && !b.moves(&p, 1, 0));
    assert!(b.moves(&p, 1, 2));
}

#[test]
fn stale_chars_moves_nothing() {
    let mut b = Board::new(&[(1, lib(0)), (3, lib(0))]);
    assert!(b.pinned().is_some());
    b.d.regions().bump(facet::ZONE);
    assert!(b.d.fresh_mask() & ViewId::Chars.bit() as u32 == 0);
    assert!(b.pinned().is_none());
    // A buffer too small for a slot bit moves nothing either.
    b.pull();
    let mut small = [0u32; 1];
    assert!(!adopt::pinned(&*b.g, &mut *b.d, &mut small, &mut [0; adopt::WORDS]));
}

#[test]
fn an_equal_row_writes_nothing() {
    let mut b = Board::new(&[(1, lib(0)), (1, lib(0))]);
    let p = b.pinned().expect("fresh");
    assert!(b.moves(&p, 0, 1));
    let root = Box::new(*b.d);
    let before = b.row(1);
    assert!(!adopt::adopt_row(&root.view(), &mut b.d.parts(), 0, 1));
    assert_eq!(b.row(1), before);
    adopt::adopted(&mut *b.d, false);
    assert!(b.d.fresh_mask() & ViewId::Chars.bit() as u32 != 0);
}

#[test]
fn adopted_keeps_dependents_fresh_and_matches_rebuild() {
    let mut b = Board::new(&[(1, lib(0)), (3, lib(0)), (1, zone::hand(1)), (3, zone::hand(1))]);
    let p = b.pinned().expect("chars is fresh");
    assert!(b.moves(&p, 0, 1) && b.moves(&p, 2, 3));
    let root = Box::new(*b.d);
    b.swap_cards(0, 1);
    b.swap_cards(2, 3);
    let moved = adopt::adopt_row(&root.view(), &mut b.d.parts(), 1, 0)
        | adopt::adopt_row(&root.view(), &mut b.d.parts(), 0, 1)
        | adopt::adopt_row(&root.view(), &mut b.d.parts(), 3, 2)
        | adopt::adopt_row(&root.view(), &mut b.d.parts(), 2, 3);
    assert!(moved);
    adopt::adopted(&mut *b.d, moved);
    for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
        assert!(
            b.d.fresh_mask() & u32::from(v.bit()) != 0,
            "{v:?} should stay in fresh_mask"
        );
        assert!(
            derive::is_fresh(&b.d.parts().dr, v),
            "{v:?} stamp should stay fresh"
        );
        assert_eq!(
            derive::pull(&*b.g, &mut *b.d, &Prog, &mut *b.w, v).expect("pull"),
            derive::Pull::Fresh,
            "{v:?} should not rebuild after plain row adoption"
        );
    }
    assert!(b.equals_rebuild());

    // A dependent that was already stale before `adopted` must stay stale.
    b.d.parts().dr.unfresh(u32::from(ViewId::SbaCand.bit()));
    let root2 = Box::new(*b.d);
    b.swap_cards(0, 1);
    let moved2 = adopt::adopt_row(&root2.view(), &mut b.d.parts(), 1, 0)
        | adopt::adopt_row(&root2.view(), &mut b.d.parts(), 0, 1);
    assert!(moved2);
    adopt::adopted(&mut *b.d, moved2);
    assert!(b.d.fresh_mask() & u32::from(ViewId::TrigIndex.bit()) != 0);
    assert!(b.d.fresh_mask() & u32::from(ViewId::ReplIndex.bit()) != 0);
    assert!(b.d.fresh_mask() & u32::from(ViewId::SbaCand.bit()) == 0);
    assert!(b.equals_rebuild());
}
