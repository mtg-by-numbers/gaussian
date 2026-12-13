//! CR 613.7, 613.8a, 205.3d: an effect made twice or three times (a land
//! animated again and again until end of turn) must not wait for a later effect
//! that takes the card type creature away. The repeat finds its types already
//! on the object, but what it does (add the same types to the same object) is
//! unchanged, so nothing makes it depend on the later effect and the later
//! effect, with the newest timestamp, applies last whatever the repeat count.
//! A creature type that is added by an older effect still waits for the newer
//! effect that makes the object a creature: only the card types may make the
//! difference.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND};
use gx_prog::filter::ALL_CREATURE_TYPES;
use gx_prog::subtype_kinds::ty as st_ty;
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, layer};
use gx_view::chars;
use gx_view::derive::{self, Buffer, ViewId};

type St = lay::Store;
type Dv = lay::Derived;
const N: usize = lay::N;

const CARD_LAND: u16 = 1;
/// An invented creature subtype id.
const SCOUT: u16 = 7;

const R_ANIMATE_ONE: u16 = 100;
const R_ANIMATE_ALL: u16 = 101;
const R_SET_ARTIFACT: u16 = 102;
const R_REMOVE_CREATURE: u16 = 103;
const R_ADD_SCOUT: u16 = 104;
const R_ADD_CREATURE: u16 = 105;

fn part(op: Op, arg: u64) -> Part {
    Part {
        ext: 0,
        layer: layer::L4,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter: Filter::SELF,
    }
}

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if card == CARD_LAND { LAND } else { 0 },
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn subtype_types(&self, id: u16) -> u16 {
        if id == SCOUT { st_ty::CREATURE } else { 0 }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let creature = u64::from(CREATURE);
        match (routine, i) {
            (R_ANIMATE_ONE, 0) => Some(part(Op::AddTypes, creature)),
            (R_ANIMATE_ONE, 1) => Some(part(Op::AddSubtypes, u64::from(SCOUT))),
            (R_ANIMATE_ALL, 0) => Some(part(Op::AddTypes, creature)),
            (R_ANIMATE_ALL, 1) => Some(part(Op::AddSubtypes, ALL_CREATURE_TYPES)),
            (R_SET_ARTIFACT, 0) => Some(part(Op::SetTypes, u64::from(ARTIFACT))),
            (R_REMOVE_CREATURE, 0) => Some(part(Op::RemoveTypes, creature)),
            (R_ADD_SCOUT, 0) => Some(part(Op::AddSubtypes, u64::from(SCOUT))),
            (R_ADD_CREATURE, 0) => Some(part(Op::AddTypes, creature)),
            _ => None,
        }
    }
}

fn create_land(g: &mut St, d: &mut Dv) -> u32 {
    let ev = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(CARD_LAND));
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[])
        .expect("create")
        .to_u32()
}

fn add_record(g: &mut St, d: &mut Dv, land: u32, routine: u16, row: u32) {
    let rec = CeRecord {
        src: land,
        scope: land,
        routine,
        ..CeRecord::ZERO
    };
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut words));
    emit::<NoJournal, (), St>(g, d, &mut (), &Event::new(EventKind::CeAdd, 0).with_c(row), &words)
        .expect("ce add");
}

/// The land's card types and whether it has the creature type after the
/// records `routines` were added in order (oldest first).
fn run(routines: &[u16]) -> (u16, bool, bool) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let land = create_land(&mut g, &mut d);
    for (k, &r) in routines.iter().enumerate() {
        add_record(&mut g, &mut d, land, r, k as u32);
    }
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("pull chars");
    let e = chars::get(&d.view(), 0).expect("land chars");
    let has_scout = chars::subtypes(&Prog, &e).contains(&SCOUT);
    let all = e.flags & chars::ch_flag::ALL_CREATURE_TYPES != 0;
    (chars::types(&e), has_scout, all)
}

fn repeated(animate: u16, later: u16, n: usize) -> Vec<u16> {
    let mut v = vec![animate; n];
    v.push(later);
    v
}

#[test]
fn a_repeat_does_not_wait_for_a_later_type_change() {
    for animate in [R_ANIMATE_ONE, R_ANIMATE_ALL] {
        for n in 1..=3 {
            let (t, scout, all) = run(&repeated(animate, R_SET_ARTIFACT, n));
            assert_eq!(t, ARTIFACT, "set types, {n} records of {animate}");
            assert!(!scout && !all, "no creature type on an artifact ({n})");
            let (t, scout, all) = run(&repeated(animate, R_REMOVE_CREATURE, n));
            assert_eq!(t, LAND, "remove creature, {n} records of {animate}");
            assert!(!scout && !all, "no creature type on a land ({n})");
        }
    }
}

#[test]
fn a_creature_type_still_waits_for_the_effect_that_makes_the_object_a_creature() {
    let (t, scout, _) = run(&[R_ADD_SCOUT, R_ADD_CREATURE]);
    assert_eq!(t, LAND | CREATURE);
    assert!(scout, "the older creature type applies after the newer type");
}
