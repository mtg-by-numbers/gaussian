//! Counted P/T statics and CDAs combining a subtype filter with [`Extra`]
//! tests (`COUNT_OTHER_SOURCE`, negated card types, etc.; CR 205.3m, 604.3,
//! 611.3a, 613.4a, 613.4c). Both battlefield (`count_if`) and graveyard
//! (`count_yards_if`) arms must enforce `subtype` alongside `Extra::passes`.
//! Nothing allocates on the armed walk.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    COUNT_OTHER_SOURCE, COUNT_PLUS_YARD, COUNT_TYPES_NOT_SHIFT, COUNT_YARD, Face, Filter, Op, Part,
    Program, Rel, Static, layer, zone_bit,
};
use gx_view::chars;
use gx_view::derive::Buffer;

type St = lay::Store;
type Dv = lay::Derived;
const N: usize = lay::N;

const SUB_VERMIN: u16 = 201;
const SUB_BEAST: u16 = 202;

const S_PUMP_OTHER_VERMIN: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: 0,
}];
const S_CDA_OTHER_VERMIN: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: zone_bit::ALL,
}];
const S_YARD_NONART_VERMIN: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];
const S_BOTH_OTHER_VERMIN: [Static; 1] = [Static {
    routine: 4,
    parts: 1,
    zones: 0,
}];
const S_ADD_VERMIN: [Static; 1] = [Static {
    routine: 5,
    parts: 1,
    zones: 0,
}];

fn part(layer: u8, op: Op, arg: u64, cda: bool) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p: 1,
        t: 1,
        from_regs: false,
        cda,
        filter: Filter::SELF,
    }
}

/// Hand-built program:
/// - card 1: 1/1 Vermin creature; +1/+1 for each other Vermin creature you control
/// - card 2: 0/0 Vermin creature; CDA P/T equal to other Vermin creatures on the battlefield
/// - card 3: 1/1 creature; +1/+1 for each nonartifact Vermin creature card in your graveyard
/// - card 4: 1/1 Vermin creature; +1/+1 for each other Vermin creature on the battlefield or in graveyards
/// - card 5: plain Vermin creature (2/2)
/// - card 6: plain Beast creature (2/2)
/// - card 7: plain subtype-less creature (2/2)
/// - card 8: artifact Vermin creature (2/2)
/// - card 9: enchantment adding `SUB_VERMIN` to creatures you control in layer 4
struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            1 | 3 | 4 => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                ..Face::default()
            },
            2 => Face {
                types: CREATURE,
                power: 0,
                toughness: 0,
                ..Face::default()
            },
            5..=7 => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            8 => Face {
                types: CREATURE | ARTIFACT,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            9 => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        let mut s = [0u16; SUBTYPE_CELLS];
        match card {
            1 | 2 | 4 | 5 | 8 => s[0] = SUB_VERMIN,
            6 => s[0] = SUB_BEAST,
            _ => {}
        }
        s
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            1 => &S_PUMP_OTHER_VERMIN,
            2 => &S_CDA_OTHER_VERMIN,
            3 => &S_YARD_NONART_VERMIN,
            4 => &S_BOTH_OTHER_VERMIN,
            9 => &S_ADD_VERMIN,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let sub = u64::from(SUB_VERMIN) << 32;
        Some(match routine {
            1 => part(
                layer::L7C,
                Op::ModPtCount,
                u64::from(CREATURE) | (1 << 16) | sub | COUNT_OTHER_SOURCE,
                false,
            ),
            2 => part(
                layer::L7A,
                Op::SetPtCount,
                u64::from(CREATURE) | sub | COUNT_OTHER_SOURCE,
                true,
            ),
            3 => part(
                layer::L7C,
                Op::ModPtCount,
                u64::from(CREATURE)
                    | (1 << 16)
                    | sub
                    | COUNT_YARD
                    | (u64::from(ARTIFACT) << COUNT_TYPES_NOT_SHIFT),
                false,
            ),
            4 => part(
                layer::L7C,
                Op::ModPtCount,
                u64::from(CREATURE) | sub | COUNT_PLUS_YARD | COUNT_OTHER_SOURCE,
                false,
            ),
            5 => Part {
                ext: 0,
                layer: layer::L4,
                op: Op::AddSubtypes,
                arg: u64::from(SUB_VERMIN),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter {
                    types_any: CREATURE,
                    ctl: Rel::You,
                    ..Filter::default()
                },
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

fn game() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    )
}

fn chars_same(a: &Dv, b: &Dv) -> bool {
    (0..lay::S).all(|si| {
        let mut x = chars::get(&a.view(), si).unwrap_or(ChEntry::ZERO);
        let mut y = chars::get(&b.view(), si).unwrap_or(ChEntry::ZERO);
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    })
}

fn assert_oracle(g: &St, d: &mut Dv, x: &mut Scratch, what: &str) {
    let mut full = Dv::ZERO;
    chars::pull(g, &mut full, &Prog, x).expect("rebuild");
    assert!(chars_same(d, &full), "{what}: incremental chars differs");
}

#[test]
fn mod_pt_count_other_source_enforces_subtype() {
    let (mut g, mut d, mut x) = game();
    // Seat 0: source (0, Vermin), another Vermin (1), a Beast (2), a subtype-less
    // creature (3). Seat 1: a Vermin (4).
    create(&mut g, &mut d, 0, 1, 0);
    create(&mut g, &mut d, 1, 5, 0);
    create(&mut g, &mut d, 2, 6, 0);
    create(&mut g, &mut d, 3, 7, 0);
    create(&mut g, &mut d, 4, 5, 1);

    let _arm = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull 1");
    let v = d.view();
    // Only slot 1 is another Vermin creature controlled by seat 0: 1/1 + 1/1 = 2/2.
    assert_eq!(chars::power(&v, 0), Some(2));
    assert_eq!(chars::toughness(&v, 0), Some(2));
    assert_oracle(&g, &mut d, &mut x, "other-source subtype pump");

    // Layer-4 subtype addition turns slots 2 and 3 into Vermin too: 1 + 3 = 4/4.
    create(&mut g, &mut d, 5, 9, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull 2");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(4));
    assert_eq!(chars::toughness(&v, 0), Some(4));
    assert_oracle(&g, &mut d, &mut x, "layer-4 subtype added");
}

#[test]
fn set_pt_count_other_source_enforces_subtype() {
    let (mut g, mut d, mut x) = game();
    // Source CDA (0, Vermin) counts other Vermin creatures under any control:
    // slot 1 (seat 0 Vermin) and slot 2 (seat 1 Vermin) count; slot 3 (Beast) does not.
    create(&mut g, &mut d, 0, 2, 0);
    create(&mut g, &mut d, 1, 5, 0);
    create(&mut g, &mut d, 2, 5, 1);
    create(&mut g, &mut d, 3, 6, 0);

    let _arm = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull cda");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(2));
    assert_eq!(chars::toughness(&v, 0), Some(2));
    assert_oracle(&g, &mut d, &mut x, "other-source subtype cda");
}

#[test]
fn yard_count_with_extra_enforces_subtype() {
    let (mut g, mut d, mut x) = game();
    // Source (0, 1/1) counts nonartifact Vermin creature cards in seat 0's graveyard:
    // slot 1 (Vermin) counts; slot 2 (Beast) fails subtype; slot 3 (artifact Vermin)
    // fails not_types; slot 4 (seat 1 Vermin) fails owner.
    create(&mut g, &mut d, 0, 3, 0);
    create_in(&mut g, &mut d, 1, 5, 0, zone::graveyard(0));
    create_in(&mut g, &mut d, 2, 6, 0, zone::graveyard(0));
    create_in(&mut g, &mut d, 3, 8, 0, zone::graveyard(0));
    create_in(&mut g, &mut d, 4, 5, 1, zone::graveyard(1));

    let _arm = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull yard");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(2));
    assert_eq!(chars::toughness(&v, 0), Some(2));
    assert_oracle(&g, &mut d, &mut x, "yard extra subtype");
}

#[test]
fn battlefield_plus_yard_count_with_other_enforces_subtype() {
    let (mut g, mut d, mut x) = game();
    // Source (0, Vermin, 1/1) counts other Vermin creatures on battlefield or in
    // graveyards: slot 1 (bf Vermin) and slot 3 (gy Vermin) count; source (0),
    // slot 2 (bf Beast), and slot 4 (gy Beast) do not -> 1 + 2 = 3/3.
    create(&mut g, &mut d, 0, 4, 0);
    create(&mut g, &mut d, 1, 5, 0);
    create(&mut g, &mut d, 2, 6, 0);
    create_in(&mut g, &mut d, 3, 5, 1, zone::graveyard(1));
    create_in(&mut g, &mut d, 4, 6, 1, zone::graveyard(1));

    let _arm = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("pull both");
    let v = d.view();
    assert_eq!(chars::power(&v, 0), Some(3));
    assert_eq!(chars::toughness(&v, 0), Some(3));
    assert_oracle(&g, &mut d, &mut x, "both-zones extra subtype");
}
