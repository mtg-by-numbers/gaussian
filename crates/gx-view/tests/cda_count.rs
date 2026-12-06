//! Counted P/T characteristic-defining abilities (`Op::SetPtCount`, CR 604.3,
//! 613.4a): subtype-filtered permanent counts (reading working subtypes after
//! layer 4, skipping phased-out permanents, respecting controller relation)
//! and hand-size counts (`COUNT_HAND`). Nothing allocates on the armed walk.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    COUNT_HAND, Face, Filter, Op, Part, Program, Rel, Static, layer, zone_bit,
};
use gx_view::chars;
use gx_view::derive::Buffer;

type St = lay::Store;
type Dv = lay::Derived;
const N: usize = lay::N;

const SUB_WOODS: u16 = 101;
const SUB_FIELD: u16 = 102;

const S_CDA_WOODS_YOURS: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: zone_bit::ALL,
}];
const S_CDA_WOODS_ANY: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: zone_bit::ALL,
}];
const S_ADD_WOODS: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];
const S_CDA_HAND: [Static; 1] = [Static {
    routine: 4,
    parts: 1,
    zones: zone_bit::ALL,
}];
const S_CDA_BASICS: [Static; 1] = [Static {
    routine: 5,
    parts: 1,
    zones: zone_bit::ALL,
}];

/// The signature's supertype bit of "basic" (`02-signature.toml`).
const BASIC: u8 = 1;

/// Hand-built program:
/// - card 1: 0/0 creature with CDA `Op::SetPtCount` counting lands you control with `SUB_WOODS`
/// - card 2: land with subtype `SUB_WOODS`
/// - card 3: land with subtype `SUB_FIELD`
/// - card 4: plain land with no subtype
/// - card 5: 0/0 creature with CDA `Op::SetPtCount` counting any permanent with `SUB_WOODS`
/// - card 6: enchantment adding `SUB_WOODS` to lands you control in layer 4
/// - card 7: 0/0 creature with CDA `Op::SetPtCount` counting cards in your hand (`COUNT_HAND`)
/// - card 8: a basic land
/// - card 9: 0/0 creature with CDA `Op::SetPtCount` counting basic lands you control (`ext`)
struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: match card {
                1 | 5 | 7 | 9 => CREATURE,
                2..=4 | 8 => LAND,
                6 => ENCHANTMENT,
                _ => 0,
            },
            power: 0,
            toughness: 0,
            supertypes: if card == 8 { BASIC } else { 0 },
            ..Face::default()
        }
    }

    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        let mut s = [0u16; SUBTYPE_CELLS];
        match card {
            2 => s[0] = SUB_WOODS,
            3 => s[0] = SUB_FIELD,
            _ => {}
        }
        s
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            1 => &S_CDA_WOODS_YOURS,
            5 => &S_CDA_WOODS_ANY,
            6 => &S_ADD_WOODS,
            7 => &S_CDA_HAND,
            9 => &S_CDA_BASICS,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            1 => Part {
                ext: 0,
                layer: layer::L7A,
                op: Op::SetPtCount,
                arg: u64::from(LAND) | (1 << 16) | (u64::from(SUB_WOODS) << 32),
                p: 1,
                t: 1,
                from_regs: false,
                cda: true,
                filter: Filter::SELF,
            },
            2 => Part {
                ext: 0,
                layer: layer::L7A,
                op: Op::SetPtCount,
                arg: u64::from(SUB_WOODS) << 32,
                p: 1,
                t: 1,
                from_regs: false,
                cda: true,
                filter: Filter::SELF,
            },
            3 => Part {
                ext: 0,
                layer: layer::L4,
                op: Op::AddSubtypes,
                arg: u64::from(SUB_WOODS),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter {
                    types_any: LAND,
                    ctl: Rel::You,
                    ..Filter::default()
                },
            },
            4 => Part {
                ext: 0,
                layer: layer::L7A,
                op: Op::SetPtCount,
                arg: COUNT_HAND,
                p: 1,
                t: 1,
                from_regs: false,
                cda: true,
                filter: Filter::SELF,
            },
            5 => Part {
                ext: u16::from(BASIC),
                layer: layer::L7A,
                op: Op::SetPtCount,
                arg: u64::from(LAND) | (1 << 16),
                p: 1,
                t: 1,
                from_regs: false,
                cda: true,
                filter: Filter::SELF,
            },
            _ => return None,
        })
    }
}

fn create_in(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: u32, dest: u8) {
    let to = pack_dest(dest, Pos::Bottom);
    let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(card | (owner << 24));
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("create");
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: u32) {
    create_in(g, d, slot, card, owner, zone::battlefield(N));
}

fn obj(g: &St, slot: usize) -> u32 {
    ObjRef {
        slot: slot as u16,
        incarnation: g.slots[slot].incarnation,
    }
    .to_u32()
}

fn game() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    )
}

#[test]
fn set_pt_count_counts_only_matching_subtype() {
    let (mut g, mut d, mut x) = game();
    // Seat 0: CDA creature (slot 0), two SUB_WOODS lands (1, 2), one SUB_FIELD
    // land (3), one subtype-less land (4), and an any-controller CDA creature (5).
    // Seat 1: one SUB_WOODS land (6).
    create(&mut g, &mut d, 0, 1, 0);
    create(&mut g, &mut d, 1, 2, 0);
    create(&mut g, &mut d, 2, 2, 0);
    create(&mut g, &mut d, 3, 3, 0);
    create(&mut g, &mut d, 4, 4, 0);
    create(&mut g, &mut d, 5, 5, 0);
    create(&mut g, &mut d, 6, 2, 1);

    let _arm = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull 1");
    let v = d.view();
    // Only seat 0's two SUB_WOODS lands count; SUB_FIELD, plain land, and seat 1's do not.
    assert_eq!(chars::power(&v, 0), Some(2));
    assert_eq!(chars::toughness(&v, 0), Some(2));
    // Any-controller subtype CDA counts seat 0's two plus seat 1's one = 3.
    assert_eq!(chars::power(&v, 5), Some(3));
    assert_eq!(chars::toughness(&v, 5), Some(3));

    // Phasing out one of seat 0's SUB_WOODS lands drops both counts by 1 (CR 702.26b).
    let phase = Event::new(EventKind::PhaseOut, 0).with_a(obj(&g, 1));
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &phase, &[]).expect("phase out");
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull 2");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(1));
    assert_eq!(chars::toughness(&v, 0), Some(1));
    assert_eq!(chars::power(&v, 5), Some(2));
    assert_eq!(chars::toughness(&v, 5), Some(2));

    // A layer-4 static adding SUB_WOODS to seat 0's lands turns slots 3 and 4
    // into SUB_WOODS too: seat 0 now has 3 phased-in SUB_WOODS lands (2, 3, 4).
    create(&mut g, &mut d, 7, 6, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull 3");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(3));
    assert_eq!(chars::toughness(&v, 0), Some(3));
    assert_eq!(chars::power(&v, 5), Some(4));
    assert_eq!(chars::toughness(&v, 5), Some(4));

    // Moving one SUB_WOODS land to the graveyard updates the CDA on incremental pull.
    let die = Event::zone_move(
        0,
        obj(&g, 2),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &die, &[]).expect("destroy");
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull 4");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(2));
    assert_eq!(chars::toughness(&v, 0), Some(2));
}

#[test]
fn set_pt_count_hand_counts_controller_hand_only() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 7, 0);
    create_in(&mut g, &mut d, 1, 4, 0, zone::hand(0));
    create_in(&mut g, &mut d, 2, 4, 0, zone::hand(0));
    create_in(&mut g, &mut d, 3, 4, 1, zone::hand(1));

    let _arm = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull hand 1");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(2));
    assert_eq!(chars::toughness(&v, 0), Some(2));

    create_in(&mut g, &mut d, 4, 4, 0, zone::hand(0));
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull hand 2");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(3));
    assert_eq!(chars::toughness(&v, 0), Some(3));
}

#[test]
fn set_pt_count_ext_counts_only_objects_with_the_supertype() {
    let (mut g, mut d, mut x) = game();
    // Seat 0: the counter (slot 0), two basic lands (1, 2), one other land (3);
    // seat 1: one basic land (4).
    create(&mut g, &mut d, 0, 9, 0);
    create(&mut g, &mut d, 1, 8, 0);
    create(&mut g, &mut d, 2, 8, 0);
    create(&mut g, &mut d, 3, 4, 0);
    create(&mut g, &mut d, 4, 8, 1);

    let _arm = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull ext 1");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(2));
    assert_eq!(chars::toughness(&v, 0), Some(2));

    create(&mut g, &mut d, 5, 8, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull ext 2");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(3));
}
