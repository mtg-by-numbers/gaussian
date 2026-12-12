//! A card put on the bottom of a library in a random order is a new object
//! (CR 400.7), so a `ce` entry that names it as its source must be built again
//! before the layer walk reads it: a counted size works in a library too (CR
//! 604.3). `LibraryRandomBottom` is the one kind that writes `INCARNATION`
//! without `ZONE` or `CHARS_BASE` (03 "Invariants").

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, LAND};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, zone_bit};
use gx_view::chars;
use gx_view::derive::Buffer;

/// Invented cards: a creature whose size is the number of lands its controller
/// has, and a land.
const COUNTER: u16 = 1;
const PLOT: u16 = 2;

const SIZE: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: zone_bit::ALL,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if card == COUNTER { CREATURE } else { LAND },
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == COUNTER { &SIZE } else { &[] }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 1 && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7A,
            op: Op::SetPtCount,
            arg: u64::from(LAND) | (1 << 16),
            p: 1,
            t: 1,
            from_regs: false,
            cda: true,
            filter: Filter::SELF,
        })
    }
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16, to: u8) {
    let ev = Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
        .with_b(u32::from(card));
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("create");
}

/// The size of `slot`, every slot's entry checked against a rebuild from zero.
fn size(g: &St, d: &mut Dv, x: &mut Scratch, slot: usize) -> (i16, i16) {
    chars::pull(g, d, &Prog, x).expect("pull");
    let mut full = Box::new(Dv::ZERO);
    chars::pull(g, &mut *full, &Prog, x).expect("rebuild");
    for si in 0..S {
        let entry = |v: &Dv| {
            chars::get(&v.view(), si).map(|mut e| {
                (e.r#gen, e.changed) = (0, 0);
                e
            })
        };
        assert_eq!(entry(d), entry(&full), "slot {si}");
    }
    let e = chars::get(&d.view(), slot).expect("entry");
    (e.power, e.toughness)
}

#[test]
fn a_counted_size_survives_a_random_bottom() {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = N as u8;
    create(&mut g, &mut d, 0, COUNTER, zone::library(0));
    create(&mut g, &mut d, 1, PLOT, zone::library(0));
    create(&mut g, &mut d, 2, PLOT, zone::battlefield(N));
    create(&mut g, &mut d, 3, PLOT, zone::battlefield(N));
    assert_eq!(size(&g, &mut d, &mut x, 0), (2, 2));

    let before = g.slots[0].incarnation;
    let ev = Event::new(EventKind::LibraryRandomBottom, 1)
        .with_seat(0)
        .with_c(0);
    emit::<NoJournal, (), St>(&mut *g, &mut *d, &mut (), &ev, &[2, 1, 0]).expect("bottom");
    assert_ne!(g.slots[0].incarnation, before, "a new object");
    assert_eq!(size(&g, &mut d, &mut x, 0), (2, 2));

    // A later change of the count reaches it as well.
    create(&mut g, &mut d, 4, PLOT, zone::battlefield(N));
    assert_eq!(size(&g, &mut d, &mut x, 0), (3, 3));
}
