//! Subtypes through the layers (CR 205.3, 613.1d): a face's subtype ids
//! are the program's cells, a layer-4 part adds, removes or sets them, the
//! filter candidate carries them only for a filter that tests one, the
//! incremental walk equals a full recompute, and more ids than the cells
//! hold is a capacity stall (02 "Subtypes in faces and filters"; D6, D9).
//! Nothing allocates.

gx_alloc::install!();

use gx_prog::filter::{self as pf, Atom, Candidate, FilterCx, atom, cmp};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, DeriveError};

type St = lay::Store;
type Dv = lay::Derived;
const N: usize = lay::N;
use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND, PLANESWALKER};

/// Cards: 1 a creature with subtypes 1 and 2; 2 a static giving creatures
/// you control subtype 3; 3 a static removing subtype 1 from every
/// creature; 4 a creature whose static sets its own subtypes to 5 (CR
/// 205.1a); 5 a creature whose static adds four ids to itself.
struct Prog;

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
const S2: [Static; 1] = st(2);
const S3: [Static; 1] = st(3);
const S4: [Static; 1] = st(4);
const S6: [Static; 1] = st(6);
const S7: [Static; 1] = st(7);
const S8: [Static; 1] = st(8);
const S9: [Static; 1] = st(9);
/// Test subtype ids by kind (what `Program::subtype_types` answers).
const ELF_SUB: u16 = 20;
const FIELD_SUB: u16 = 21;
const WALKER_SUB: u16 = 22;
/// An artifact type that is also a planar type.
const SHIP_SUB: u16 = 23;
const S5: [Static; 1] = st(5);

const fn part(op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        layer: layer::L4,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

const fn creatures(ctl: Rel) -> Filter {
    Filter {
        self_only: false,
        types_any: CREATURE,
        ctl,
        other: false,
        attached: false,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: match card {
                2 | 3 => 0,
                7 => LAND,
                8 => CREATURE | PLANESWALKER,
                _ => CREATURE,
            },
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _: u8) -> pf::Subtypes {
        match card {
            1 => [1, 2, 0, 0],
            4 => [1, 0, 0, 0],
            6 => [ELF_SUB, 0, 0, 0],
            7 => [FIELD_SUB, 0, 0, 0],
            8 => [ELF_SUB, WALKER_SUB, SHIP_SUB, 0],
            9 => [ELF_SUB, FIELD_SUB, WALKER_SUB, SHIP_SUB],
            _ => [0; 4],
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            ELF_SUB => CREATURE | 1 << 7,
            FIELD_SUB => LAND,
            WALKER_SUB => PLANESWALKER,
            SHIP_SUB => ARTIFACT | 1 << 10,
            _ => 0,
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            2 => &S2,
            3 => &S3,
            4 => &S4,
            5 => &S5,
            6 => &S6,
            7 => &S7,
            8 => &S8,
            9 => &S9,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (i == 0).then_some(())?;
        Some(match routine {
            2 => part(Op::AddSubtypes, 3, creatures(Rel::You)),
            3 => part(Op::RemoveSubtypes, 1, creatures(Rel::Any)),
            4 => part(Op::SetSubtypes, 5, Filter::SELF),
            5 => part(
                Op::AddSubtypes,
                6 | 7 << 16 | 8 << 32 | 9 << 48,
                Filter::SELF,
            ),
            6 => part(Op::SetTypes, u64::from(LAND), Filter::SELF),
            7 => part(Op::SetTypes, u64::from(ARTIFACT | CREATURE), Filter::SELF),
            8 => part(Op::SetTypes, u64::from(ARTIFACT | CREATURE), Filter::SELF),
            9 => part(Op::SetCreatureSubtypes, 5, Filter::SELF),
            _ => return None,
        })
    }
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: u32) {
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(card | owner << 24);
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("create");
}

fn game() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    )
}

fn sorted(mut s: pf::Subtypes) -> pf::Subtypes {
    s.sort_unstable();
    s
}

fn subtypes(d: &Dv, slot: usize) -> pf::Subtypes {
    let e = chars::get(&d.view(), slot).expect("an entry");
    sorted(chars::subtypes(&Prog, &e))
}

/// The filter "has subtype `id`" (`EQ`) or "lacks it" (`NE`).
fn has(id: i16, c: u8) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: c,
        value: id,
        clauses: 0,
    };
    f.atoms_n = 1;
    f.with_reads()
}

/// CR 205.3: the face's subtypes reach the filter; no effect, no cells.
#[test]
fn face_subtypes_reach_the_filter() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 1, 0);
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    let e = chars::get(&d.view(), 0).expect("an entry");
    assert_eq!(
        e.subtypes, [0; 4],
        "no layer-4 change: the store holds none"
    );
    let cx = FilterCx::default();
    let obj = g.obj(0).expect("live").to_u32();
    let test = |f: &pf::Filter| pf::test(f, &chars::candidate(&Prog, &e, obj, f), &cx);
    assert!(test(&has(1, cmp::EQ)) && test(&has(2, cmp::EQ)));
    assert!(!test(&has(3, cmp::EQ)) && test(&has(3, cmp::NE)));
    // A filter with no subtype atom leaves the cells empty.
    let plain = chars::candidate(&Prog, &e, obj, &pf::Filter::ANY);
    assert_eq!(plain.subtypes, [0; 4]);
    assert_eq!(armed.disarm(), 0);
}

/// CR 613.1d, 205.1a: layer 4 adds, removes and sets subtypes; the
/// incremental walk equals a fresh one.
#[test]
fn layer_four_adds_removes_and_sets() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 1, 0);
    create(&mut g, &mut d, 1, 4, 1);
    create(&mut g, &mut d, 2, 2, 0);
    let mut fresh = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert_eq!(subtypes(&d, 0), [0, 1, 2, 3], "seat 0's creature gains 3");
    assert_eq!(subtypes(&d, 1), [0, 0, 0, 5], "set replaces the face's");
    create(&mut g, &mut d, 3, 3, 1);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert_eq!(
        subtypes(&d, 0),
        [0, 0, 2, 3],
        "1 removed in timestamp order"
    );
    chars::pull(&*g, &mut *fresh, &Prog, &mut *x).expect("chars builds");
    for s in 0..4 {
        assert_eq!(subtypes(&d, s), subtypes(&fresh, s));
    }
    let c = chars::get(&d.view(), 0).expect("an entry");
    let f = has(1, cmp::NE);
    let obj = g.obj(0).expect("live").to_u32();
    assert!(pf::test(
        &f,
        &chars::candidate(&Prog, &c, obj, &f),
        &FilterCx::default()
    ));
    assert_eq!(armed.disarm(), 0);
}

/// More subtypes than the cells hold stalls the walk (02 "Limits"; D6).
#[test]
fn past_four_subtypes_is_a_capacity_stall() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 5, 0);
    create(&mut g, &mut d, 1, 2, 0);
    let armed = gx_alloc::check::arm();
    let r = chars::pull(&*g, &mut *d, &Prog, &mut *x);
    assert!(matches!(r, Err(DeriveError::Capacity(_))), "{r:?}");
    assert_eq!(armed.disarm(), 0);
}

/// The source atom (CR 109.2, "another"): the candidate that is the
/// source fails `NE`, every other passes; no source in the context, all pass.
#[test]
fn the_source_atom_reads_the_context() {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::SOURCE,
        cmp: cmp::NE,
        value: 1,
        clauses: 0,
    };
    f.atoms_n = 1;
    let c = |obj| Candidate {
        obj,
        ..Candidate::default()
    };
    let armed = gx_alloc::check::arm();
    let cx = FilterCx {
        controller: 0,
        source: 0x20_0001,
    };
    assert!(!pf::test(&f, &c(0x20_0001), &cx));
    assert!(pf::test(&f, &c(0x20_0002), &cx));
    assert!(pf::test(&f, &c(0x20_0001), &FilterCx::default()));
    assert_eq!(armed.disarm(), 0);
}

/// CR 205.1b, 205.3d: setting card types drops the subtypes that fit none
/// of the new types. A creature that becomes a land loses its creature
/// types; a land that becomes an artifact creature loses its land types; a
/// planeswalker type goes when the object stops being a planeswalker, an
/// artifact type (that is also a planar type) stays on an artifact.
#[test]
fn set_types_drops_subtypes_that_no_longer_fit() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 6, 0);
    create(&mut g, &mut d, 1, 7, 0);
    create(&mut g, &mut d, 2, 8, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert_eq!(subtypes(&d, 0), [0; 4], "creature to land");
    assert_eq!(subtypes(&d, 1), [0; 4], "land to artifact creature");
    assert_eq!(
        subtypes(&d, 2),
        [0, 0, ELF_SUB, SHIP_SUB],
        "the planeswalker type goes, the creature and artifact types stay"
    );
}

/// CR 205.3m, 613.1d: setting creature types replaces the creature types
/// only; a land type, a planeswalker type (205.3j) and an artifact type that
/// is also a planar type (205.3n) stay.
#[test]
fn set_creature_types_keeps_every_other_kind() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 9, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert_eq!(subtypes(&d, 0), [5, FIELD_SUB, WALKER_SUB, SHIP_SUB]);
}
