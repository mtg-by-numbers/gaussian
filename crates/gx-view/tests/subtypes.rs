//! Subtypes through the layers (CR 205.3, 613.1d): a face's subtype ids
//! are the program's cells, a layer-4 part adds, removes or sets them, the
//! filter candidate carries them only for a filter that tests one, the
//! incremental walk equals a full recompute, and more ids than the cells
//! hold is a capacity stall (02 "Subtypes in faces and filters"; D6, D9).
//! Nothing allocates.

gx_alloc::install!();

use gx_prog::filter::{self as pf, Atom, Candidate, FilterCx, atom, cmp};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, DeriveError};
use gx_view::sba_cand::counter;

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
const S10: [Static; 1] = st(10);
const S11: [Static; 1] = st(11);
const S12: [Static; 2] = [st(12)[0], st(13)[0]];
const S13: [Static; 2] = [st(14)[0], st(15)[0]];
const S14: [Static; 1] = st(16);
const S15: [Static; 2] = [st(14)[0], st(17)[0]];
const S16: [Static; 1] = st(18);
const S17: [Static; 1] = st(19);
const S18: [Static; 1] = st(20);
const S19: [Static; 1] = [Static {
    routine: 21,
    parts: 2,
    zones: 0,
}];
const S20: [Static; 1] = st(22);
const S21: [Static; 1] = st(23);
const S22: [Static; 1] = st(24);
const S23: [Static; 1] = [Static {
    routine: 25,
    parts: 2,
    zones: 0,
}];
const S24: [Static; 1] = st(26);
/// Card 28: creatures you control gain four more ids (#1994).
const S26: [Static; 1] = st(28);
const S25: [Static; 1] = [Static {
    routine: 27,
    parts: 2,
    zones: 0,
}];
/// Test subtype ids by kind (what `Program::subtype_types` answers).
const ELF_SUB: u16 = 20;
const FIELD_SUB: u16 = 21;
const WALKER_SUB: u16 = 22;
/// An artifact type that is also a planar type.
const SHIP_SUB: u16 = 23;
/// A creature type no face names.
const BEAST_SUB: u16 = 24;
/// A fourth non-creature subtype to fill all four cells.
const DESERT_SUB: u16 = 25;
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
                2 | 3 | 16 => 0,
                7 | 18..=23 => LAND,
                8 => CREATURE | PLANESWALKER,
                15 => ARTIFACT | CREATURE,
                24..=27 => LAND | CREATURE,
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
            10 | 12 | 13 => [FIELD_SUB, 0, 0, 0],
            15 => [ELF_SUB, SHIP_SUB, 0, 0],
            17 => [FIELD_SUB, WALKER_SUB, SHIP_SUB, DESERT_SUB],
            22 | 23 | 25 | 27 => [FIELD_SUB, 0, 0, 0],
            24 | 26 => [FIELD_SUB, ELF_SUB, 0, 0],
            _ => [0; 4],
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            ELF_SUB | BEAST_SUB => CREATURE | 1 << 7,
            FIELD_SUB | DESERT_SUB => LAND,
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
            10 => &S10,
            11 => &S11,
            12 => &S12,
            13 => &S13,
            14 => &S14,
            15 => &S15,
            16 => &S16,
            17 | 19 => &S10,
            18 => &S17,
            20 => &S18,
            21 => &S19,
            22 => &S20,
            23 => &S21,
            24 => &S22,
            25 => &S23,
            26 => &S24,
            27 => &S25,
            28 => &S26,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if routine == 21 {
            return match i {
                0 => Some(part(Op::AddTypes, u64::from(CREATURE), Filter::SELF)),
                1 => Some(part(Op::AddSubtypes, u64::from(ELF_SUB), Filter::SELF)),
                _ => None,
            };
        }
        if routine == 25 {
            return match i {
                0 => Some(part(Op::AddSubtypes, pf::ALL_CREATURE_TYPES, Filter::SELF)),
                1 => Some(part(Op::SetSubtypes, u64::from(DESERT_SUB), Filter::SELF)),
                _ => None,
            };
        }
        if routine == 27 {
            return match i {
                0 => Some(part(Op::AddSubtypes, pf::ALL_CREATURE_TYPES, Filter::SELF)),
                1 => Some(part(Op::SetSubtypes, u64::from(BEAST_SUB), Filter::SELF)),
                _ => None,
            };
        }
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
            10 | 12 | 14 => part(Op::AddSubtypes, pf::ALL_CREATURE_TYPES, Filter::SELF),
            11 => Part {
                layer: layer::L7B,
                p: 7,
                ..part(Op::SetPower, 0, Filter::SELF)
            },
            13 => part(Op::RemoveSubtypes, u64::from(ELF_SUB), Filter::SELF),
            15 => part(Op::SetTypes, u64::from(LAND), Filter::SELF),
            16 => Part {
                layer: layer::L7B,
                t: 8,
                ..part(Op::SetToughness, 0, Filter::SELF)
            },
            17 => part(Op::RemoveTypes, u64::from(CREATURE), Filter::SELF),
            18 => part(Op::AddSubtypes, pf::ALL_CREATURE_TYPES, creatures(Rel::You)),
            19 => part(Op::AddSubtypes, u64::from(ELF_SUB), Filter::SELF),
            20 => part(Op::AddSubtypes, u64::from(DESERT_SUB), Filter::SELF),
            22 => part(Op::SetSubtypes, u64::from(ELF_SUB), Filter::SELF),
            23 => part(Op::SetSubtypes, pf::ALL_CREATURE_TYPES, Filter::SELF),
            24 => part(Op::SetSubtypes, u64::from(DESERT_SUB), Filter::SELF),
            26 => part(Op::SetSubtypes, u64::from(BEAST_SUB), Filter::SELF),
            28 => part(
                Op::AddSubtypes,
                10 | 11 << 16 | 12 << 32 | 13 << 48,
                creatures(Rel::You),
            ),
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

/// The four highest of an object's eight cells, sorted: every test here but
/// the eight-cell ones holds at most four ids.
fn sorted(mut s: pf::ObjectSubtypes) -> pf::Subtypes {
    s.sort_unstable();
    let [_, _, _, _, a, b, c, d] = s;
    [a, b, c, d]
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
        e.subtypes, [0; 8],
        "no layer-4 change: the store holds none"
    );
    let cx = FilterCx::default();
    let obj = g.obj(0).expect("live").to_u32();
    let test = |f: &pf::Filter| pf::test(f, &chars::candidate(&Prog, &e, obj, f, None), &cx);
    assert!(test(&has(1, cmp::EQ)) && test(&has(2, cmp::EQ)));
    assert!(!test(&has(3, cmp::EQ)) && test(&has(3, cmp::NE)));
    // A filter with no subtype atom leaves the cells empty.
    let plain = chars::candidate(&Prog, &e, obj, &pf::Filter::ANY, None);
    assert_eq!(plain.subtypes, [0; 8]);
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
        &chars::candidate(&Prog, &c, obj, &f, None),
        &FilterCx::default()
    ));
    assert_eq!(armed.disarm(), 0);
}

/// #1994 (CR 205.3, 613.1d): a layer-4 add that gives a fifth subtype fits
/// the entry's eight cells; every reader sees all five (the cells, the
/// subtype test and a filter's candidate), and the incremental walk equals a
/// fresh one.
#[test]
fn a_fifth_subtype_fits_and_every_reader_sees_it() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 5, 0);
    create(&mut g, &mut d, 1, 2, 0);
    let mut fresh = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("five subtypes fit");
    let e = chars::get(&d.view(), 0).expect("an entry");
    let mut all = chars::subtypes(&Prog, &e);
    all.sort_unstable();
    assert_eq!(all, [0, 0, 0, 3, 6, 7, 8, 9]);
    for id in [3, 6, 9] {
        assert!(chars::has_subtype(&Prog, &e, id), "has {id}");
    }
    let obj = g.obj(0).expect("live").to_u32();
    let cx = FilterCx::default();
    let test = |f: &pf::Filter| pf::test(f, &chars::candidate(&Prog, &e, obj, f, None), &cx);
    assert!(test(&has(3, cmp::EQ)) && test(&has(9, cmp::EQ)) && !test(&has(9, cmp::NE)));
    chars::pull(&*g, &mut *fresh, &Prog, &mut *x).expect("chars builds");
    let f = chars::get(&fresh.view(), 0).expect("an entry");
    assert_eq!(chars::subtypes(&Prog, &f), chars::subtypes(&Prog, &e));
    assert_eq!(armed.disarm(), 0);
}

/// More subtypes than the eight cells hold stalls the walk (02 "Limits"; D6).
#[test]
fn past_eight_subtypes_is_a_capacity_stall() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 5, 0);
    create(&mut g, &mut d, 1, 2, 0);
    create(&mut g, &mut d, 2, 28, 0);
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
        attached: 0,
        source_card: 0,
        ..FilterCx::default()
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

/// Whether the entry in `slot` has subtype `id` by every reader's rule.
fn has_sub(d: &Dv, slot: usize, id: u16) -> bool {
    let e = chars::get(&d.view(), slot).expect("an entry");
    chars::has_subtype(&Prog, &e, id)
}

/// CR 205.3m, 702.73a: with every creature type, the object has each one
/// (the query, the filter candidate), and still only its own non-creature
/// subtype; an object without the flag has neither.
#[test]
fn all_creature_types_answer_every_reader() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 10, 0);
    create(&mut g, &mut d, 1, 6, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert!(has_sub(&d, 0, BEAST_SUB), "a creature type no cell holds");
    assert!(has_sub(&d, 0, ELF_SUB));
    assert!(has_sub(&d, 0, FIELD_SUB), "its own cell");
    assert!(
        !has_sub(&d, 0, WALKER_SUB),
        "a planeswalker type is not a creature type"
    );
    assert!(!has_sub(&d, 1, BEAST_SUB));
    let f = has(i16::try_from(ELF_SUB).expect("small"), cmp::EQ);
    let c = chars::get(&d.view(), 0).expect("an entry");
    assert!(pf::test(
        &f,
        &chars::candidate(&Prog, &c, 0, &f, None),
        &FilterCx::default()
    ));
    let none = has(i16::try_from(WALKER_SUB).expect("small"), cmp::EQ);
    assert!(!pf::test(
        &none,
        &chars::candidate(&Prog, &c, 0, &none, None),
        &FilterCx::default()
    ));
}

/// Losing one creature type leaves "every creature type" alone (CR 205.3m,
/// 613.1d); becoming a non-creature ends it (CR 205.1b).
#[test]
fn all_creature_types_survive_a_remove_and_end_with_the_type() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 12, 0);
    create(&mut g, &mut d, 1, 13, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert!(has_sub(&d, 0, ELF_SUB), "the removed one is still implied");
    assert!(has_sub(&d, 0, BEAST_SUB));
    assert!(!has_sub(&d, 1, ELF_SUB), "a land is no creature");
    assert!(!has_sub(&d, 1, BEAST_SUB));
}

/// CR 613.4b, 613.4c: a layer-7b set of base power is read before the
/// counters (7c) add to it: 7 base, two +1/+1 counters, 9 power, 3 toughness.
#[test]
fn set_power_comes_before_counters() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 11, 0);
    let o = g.obj(0).expect("live").to_u32();
    let ev = Event::new(EventKind::AddCounters, 1)
        .with_a(o)
        .with_c(u32::from(counter::PLUS_ONE) | 2 << 8);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("counters");
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    let c = chars::get(&d.view(), 0).expect("an entry");
    assert_eq!((c.power, c.toughness), (9, 3));
}

/// CR 613.4b, 613.4c: a layer-7b set of base toughness leaves power alone
/// and is read before counters (7c): 1 base power, 8 base toughness, two
/// +1/+1 counters -> 3/10.
#[test]
fn set_toughness_comes_before_counters() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 14, 0);
    let o = g.obj(0).expect("live").to_u32();
    let ev = Event::new(EventKind::AddCounters, 1)
        .with_a(o)
        .with_c(u32::from(counter::PLUS_ONE) | 2 << 8);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("counters");
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    let c = chars::get(&d.view(), 0).expect("an entry");
    assert_eq!((c.power, c.toughness), (3, 10));
}

/// CR 205.1a, 205.3d: removing a card type (`Op::RemoveTypes`) drops
/// subtypes that fit none of the remaining types and clears
/// `ALL_CREATURE_TYPES` when neither Creature nor Kindred remains.
#[test]
fn remove_types_drops_non_fitting_subtypes_and_all_creature_types() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 15, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert_eq!(subtypes(&d, 0), [0, 0, 0, SHIP_SUB]);
    assert!(!has_sub(&d, 0, ELF_SUB));
    assert!(!has_sub(&d, 0, BEAST_SUB));
    assert!(has_sub(&d, 0, SHIP_SUB));
}

/// Toggling `ALL_CREATURE_TYPES` reports `CHARS_SUBTYPES` and not
/// `CHARS_ABILITIES`, even when `ch_flag::SUBTYPES` was already set.
#[test]
fn all_creature_types_marks_chars_subtypes_changed() {
    use gx_state::event::chars_field as cf;
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 4, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("initial chars");
    create(&mut g, &mut d, 1, 16, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("after all creature types");
    let e = chars::get(&d.view(), 0).expect("an entry");
    assert_ne!(e.changed & cf::CHARS_SUBTYPES, 0);
    assert_eq!(e.changed & cf::CHARS_ABILITIES, 0);
}

/// With four non-creature subtypes and `ALL_CREATURE_TYPES`, a filter
/// testing creature types (including duplicates) still matches every tested
/// subtype without overflowing the four candidate cells.
#[test]
fn all_creature_types_matches_with_four_non_creature_subtypes() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 17, 0);
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    let c = chars::get(&d.view(), 0).expect("an entry");
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: i16::try_from(ELF_SUB).expect("small"),
        clauses: 0,
    };
    f.atoms[1] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: i16::try_from(ELF_SUB).expect("small"),
        clauses: 0,
    };
    f.atoms[2] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: i16::try_from(BEAST_SUB).expect("small"),
        clauses: 0,
    };
    f.atoms[3] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: i16::try_from(FIELD_SUB).expect("small"),
        clauses: 0,
    };
    f.atoms_n = 4;
    let f = f.with_reads();
    assert!(pf::test(
        &f,
        &chars::candidate(&Prog, &c, 0, &f, None),
        &FilterCx::default()
    ));
}

/// CR 205.3d: an object cannot gain a subtype that fits none of its card
/// types. A land ignores a creature-type grant and `ALL_CREATURE_TYPES`,
/// gains a land type, and gains a creature type once an earlier part of the
/// same effect makes it a creature.
#[test]
fn a_land_gains_no_creature_type() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 18, 0);
    create(&mut g, &mut d, 1, 19, 0);
    create(&mut g, &mut d, 2, 20, 0);
    create(&mut g, &mut d, 3, 21, 0);
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert!(
        !has_sub(&d, 0, ELF_SUB),
        "land under AddSubtypes(ELF_SUB) gains no creature type"
    );
    assert!(
        !has_sub(&d, 1, ELF_SUB),
        "land under AddSubtypes(ALL_CREATURE_TYPES) gains no creature type"
    );
    assert!(
        !has_sub(&d, 1, BEAST_SUB),
        "land under AddSubtypes(ALL_CREATURE_TYPES) has no other creature type"
    );
    assert!(
        has_sub(&d, 2, DESERT_SUB),
        "land under AddSubtypes(DESERT_SUB) gains the land type"
    );
    assert!(
        has_sub(&d, 3, ELF_SUB),
        "land made a creature by part 0 gains ELF_SUB in part 1"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 205.3d: a pure land with a land subtype keeps it when `Op::SetSubtypes`
/// tries to set a creature subtype or `ALL_CREATURE_TYPES`.
#[test]
fn set_subtypes_rejected_on_land_keeps_existing_land_subtype() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 22, 0);
    create(&mut g, &mut d, 1, 23, 0);
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert_eq!(subtypes(&d, 0), [0, 0, 0, FIELD_SUB]);
    assert!(!has_sub(&d, 0, ELF_SUB));
    assert_eq!(subtypes(&d, 1), [0, 0, 0, FIELD_SUB]);
    assert!(!has_sub(&d, 1, ELF_SUB));
    assert!(!has_sub(&d, 1, BEAST_SUB));
    assert_eq!(armed.disarm(), 0);
}

/// CR 205.1a: setting a land subtype on a land creature replaces its land
/// subtype and keeps its creature subtype.
#[test]
fn set_land_subtype_on_land_creature_keeps_creature_subtype() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 24, 0);
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert_eq!(subtypes(&d, 0), [0, 0, ELF_SUB, DESERT_SUB]);
    assert!(has_sub(&d, 0, DESERT_SUB));
    assert!(!has_sub(&d, 0, FIELD_SUB));
    assert!(has_sub(&d, 0, ELF_SUB));
    assert_eq!(armed.disarm(), 0);
}

/// CR 205.1a, 702.73a: setting a land subtype on a land creature with
/// `ALL_CREATURE_TYPES` replaces the land subtype and keeps
/// `ALL_CREATURE_TYPES`, while setting a creature subtype replaces
/// `ALL_CREATURE_TYPES` and keeps the land subtype.
#[test]
fn set_land_subtype_on_land_creature_keeps_all_creature_types() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 25, 0);
    create(&mut g, &mut d, 1, 27, 0);
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert_eq!(subtypes(&d, 0), [0, 0, 0, DESERT_SUB]);
    assert!(has_sub(&d, 0, DESERT_SUB));
    assert!(!has_sub(&d, 0, FIELD_SUB));
    assert!(has_sub(&d, 0, ELF_SUB));
    assert!(has_sub(&d, 0, BEAST_SUB));
    assert_eq!(subtypes(&d, 1), [0, 0, FIELD_SUB, BEAST_SUB]);
    assert!(has_sub(&d, 1, FIELD_SUB));
    assert!(has_sub(&d, 1, BEAST_SUB));
    assert!(!has_sub(&d, 1, ELF_SUB));
    assert_eq!(armed.disarm(), 0);
}

/// CR 205.1a: setting a creature subtype on a land creature replaces its
/// creature subtype and keeps its land subtype.
#[test]
fn set_creature_subtype_on_land_creature_keeps_land_subtype() {
    let (mut g, mut d, mut x) = game();
    create(&mut g, &mut d, 0, 26, 0);
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *x).expect("chars builds");
    assert_eq!(subtypes(&d, 0), [0, 0, FIELD_SUB, BEAST_SUB]);
    assert!(has_sub(&d, 0, FIELD_SUB));
    assert!(has_sub(&d, 0, BEAST_SUB));
    assert!(!has_sub(&d, 0, ELF_SUB));
    assert_eq!(armed.disarm(), 0);
}
