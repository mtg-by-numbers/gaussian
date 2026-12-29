//! CR 305.6 / 305.7: layer-4 basic-land replacement, layer-6 grants and
//! `RemoveAll`, `AddSubtypes`, multi-basic sets, and layer-4 CR 613.8a dependency.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};
use gx_prog::op::{Opcode, d02_ir_program_filters::Op as ProgOp};
use gx_prog::spell::{Ability, Spell};
use gx_state::event::{Event, EventKind, emit, mana};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4 as lay};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::act_sets;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::Buffer;
use gx_view::sba_cand;

const BASICS: [u16; 5] = [1, 2, 3, 4, 5]; // W U B R G
const DESERT: u16 = 6;
const RET: [ProgOp; 1] = [ProgOp::new(Opcode::Ret, 0, 0, 0, 0)];
const G_CONST: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const S: [[Static; 1]; 7] = [
    [Static { routine: 1, parts: 1, zones: 0 }],
    [Static { routine: 2, parts: 1, zones: 0 }],
    [Static { routine: 3, parts: 1, zones: 0 }],
    [Static { routine: 4, parts: 2, zones: 0 }],
    [Static { routine: 5, parts: 1, zones: 0 }],
    [Static { routine: 6, parts: 1, zones: 0 }],
    [Static { routine: 7, parts: 1, zones: 0 }],
];

// Cards: 1 util land (indestructible/prot, static +1/+1, nonmana ab), 2 Forest,
// 3 2/2 creature, 4 Set Mountain, 5 Add Swamp, 6 L6 grant,
// 7 L6 RemoveAll, 8 Tri (Set W/R/G), 9 Desert (Set Desert), 10 anim land.
struct Prog;
impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let mut f = Face::default();
        match card {
            1 => (f.types, f.keywords, f.protection) = (LAND, kw::INDESTRUCTIBLE | kw::PROTECTION, 1),
            2 => (f.types, f.supertypes) = (LAND, 1),
            3 => (f.types, f.power, f.toughness) = (CREATURE, 2, 2),
            5 => f.types = LAND,
            10 => (f.types, f.power, f.toughness, f.keywords) = (LAND | CREATURE, 2, 2, kw::INDESTRUCTIBLE),
            4 | 6 | 7 | 8 | 9 => f.types = ENCHANTMENT,
            _ => {}
        }
        f
    }
    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes { [if card == 2 { 5 } else { 0 }, 0, 0, 0, 0, 0] }
    fn subtype_types(&self, id: u16) -> u16 { if (1..=DESERT).contains(&id) { LAND } else { 0 } }
    fn basic_land_subtypes(&self) -> [u16; 5] { BASICS }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card { 1 => &S[0], 4 => &S[1], 5 => &S[2], 6 => &S[3], 7 => &S[4], 8 => &S[5], 9 => &S[6], _ => &[] }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let mk = |l, op, arg, p, t, ty| Part {
            ext: 0, layer: l, op, arg, p, t, from_regs: false, cda: false,
            filter: Filter { types_any: ty, ctl: Rel::Any, ..Filter::default() },
        };
        let tri = 1u64 | (4u64 << 16) | (5u64 << 32);
        Some(match (routine, part) {
            (1, 0) => mk(layer::L7C, Op::ModPt, 0, 1, 1, CREATURE),
            (2, 0) => mk(layer::L4, Op::SetSubtypes, 4, 0, 0, LAND),
            (3, 0) => mk(layer::L4, Op::AddSubtypes, 3, 0, 0, LAND),
            (4, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, LAND),
            (4, 1) => mk(layer::L6, Op::GrantActivated, 102, 0, 0, LAND),
            (5, 0) => mk(layer::L6, Op::RemoveAll, 0, 0, 0, LAND),
            (6, 0) => mk(layer::L4, Op::SetSubtypes, tri, 0, 0, LAND),
            (7, 0) => mk(layer::L4, Op::SetSubtypes, u64::from(DESERT), 0, 0, LAND),
            _ => return None,
        })
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        match (c, i) { (1, 0) => self.ability_by_routine(100), (2, 0) => self.ability_by_routine(101), _ => None }
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let (mana, consts): (bool, &[u32]) = match r { 100 | 102 => (false, &[]), 101 => (true, &G_CONST), _ => return None };
        Some(Ability { tap: true, mana, effect: Spell { ops: &RET, consts, routine: r, ..Spell::EMPTY }, ..Ability::default() })
    }
}

fn spawn(g: &mut lay::Store, d: &mut lay::Derived, card: u16) -> u16 {
    let slot = gx_state::free_scan::first_set_from(&g.free, 0, g.slots.len()).unwrap() as u16;
    let ev = Event::new(EventKind::ZoneMove, 0)
        .with_a(ObjRef { slot, incarnation: 0 }.to_u32()).with_b(u32::from(card))
        .with_c(pack_dest(zone::battlefield(lay::N), Pos::Bottom)).with_cause(Cause::Create as u8);
    emit::emit::<NoJournal, (), lay::Store>(g, d, &mut (), &ev, &[]).unwrap();
    slot
}
fn leave(g: &mut lay::Store, d: &mut lay::Derived, slot: u16) {
    let ev = Event::new(EventKind::ZoneMove, 0).with_a(g.obj(slot).unwrap().to_u32())
        .with_c(pack_dest(zone::graveyard(0), Pos::Bottom)).with_cause(Cause::Destroy as u8);
    emit::emit::<NoJournal, (), lay::Store>(g, d, &mut (), &ev, &[]).unwrap();
}

#[test]
fn cr305_6_and_305_7_layers_abilities_and_dependencies() {
    let (mut g, mut d, mut sc) = (Box::new(lay::Store::EMPTY), Box::new(lay::Derived::ZERO), Box::new(Scratch::ZERO));
    let (land, crit, setter) = (spawn(&mut g, &mut d, 1) as usize, spawn(&mut g, &mut d, 3) as usize, spawn(&mut g, &mut d, 4));
    sba_cand::pull(&*g, &mut *d, &Prog, &mut *sc).unwrap();
    let v = d.view();
    let e = chars::get(&v, land).unwrap();
    assert_eq!((chars::subtypes(&Prog, &e)[0], chars::keywords(&e), e.protection), (4, 0, 0));
    assert_ne!(e.flags & ch_flag::LOST_ALL, 0);
    assert_eq!((chars::power(&v, crit), act_sets::masks(&v, land)), (Some(2), [0, 2, 2]));
    assert!(act_sets::ability_at(&Prog, &v, Some((1, 0)), land, 0).is_none());
    assert_eq!(act_sets::ability_at(&Prog, &v, Some((1, 0)), land, 1).unwrap().effect.consts[0], mana::word(mana::key(0, 3, mana::GENERIC), 1));

    // Layer-6 grants survive CR 305.7; Layer-6 RemoveAll strips intrinsic mana too.
    let (grant, _) = (spawn(&mut g, &mut d, 6), sba_cand::pull(&*g, &mut *d, &Prog, &mut *sc).unwrap());
    let v = d.view();
    assert_eq!((chars::keywords(&chars::get(&v, land).unwrap()), act_sets::masks(&v, land)), (kw::FLYING, [2, 4, 6]));
    let hush = spawn(&mut g, &mut d, 7);
    sba_cand::pull(&*g, &mut *d, &Prog, &mut *sc).unwrap();
    assert_eq!(act_sets::masks(&d.view(), land), [0, 0, 0]);

    // Removing setter, grant, and hush restores printed abilities and static +1/+1.
    for s in [hush, grant, setter] { leave(&mut g, &mut d, s); }
    sba_cand::pull(&*g, &mut *d, &Prog, &mut *sc).unwrap();
    let v = d.view();
    assert_eq!((chars::get(&v, land).unwrap().flags & ch_flag::LOST_ALL, chars::power(&v, crit), act_sets::masks(&v, land)), (0, Some(3), [1, 0, 1]));

    // AddSubtypes(Swamp) on Forest keeps printed {G} and adds {B}; Set(Mountain) silences older Add(Swamp) (CR 613.8a).
    let (forest, adder) = (spawn(&mut g, &mut d, 2) as usize, spawn(&mut g, &mut d, 5));
    sba_cand::pull(&*g, &mut *d, &Prog, &mut *sc).unwrap();
    assert_eq!(act_sets::masks(&d.view(), forest), [0, 3, 3]);
    assert_eq!(act_sets::ability_at(&Prog, &d.view(), Some((2, 0)), forest, 1).unwrap().effect.consts[0], mana::word(mana::key(0, 2, mana::GENERIC), 1));
    let setter2 = spawn(&mut g, &mut d, 4);
    sba_cand::pull(&*g, &mut *d, &Prog, &mut *sc).unwrap();
    let ea = chars::get(&d.view(), adder as usize).unwrap();
    assert_eq!((chars::has_subtype(&Prog, &ea, 4), chars::has_subtype(&Prog, &ea, 3)), (true, false));
    leave(&mut g, &mut d, setter2);
    leave(&mut g, &mut d, adder);

    // Nonbasic Desert keeps abilities; Tri-basic grants W, R, G.
    let (anim, ds) = (spawn(&mut g, &mut d, 10) as usize, spawn(&mut g, &mut d, 9));
    sba_cand::pull(&*g, &mut *d, &Prog, &mut *sc).unwrap();
    assert_eq!(chars::get(&d.view(), anim).unwrap().flags & ch_flag::LOST_ALL, 0);
    leave(&mut g, &mut d, ds);
    spawn(&mut g, &mut d, 8);
    sba_cand::pull(&*g, &mut *d, &Prog, &mut *sc).unwrap();
    let v2 = d.view();
    assert_eq!(act_sets::masks(&v2, anim), [0, 7, 7]);
    let cols: Vec<u32> = (0..3).map(|i| act_sets::ability_at(&Prog, &v2, Some((10, 0)), anim, i).unwrap().effect.consts[0]).collect();
    assert_eq!(cols, [0, 3, 4].map(|c| mana::word(mana::key(0, c, mana::GENERIC), 1)).to_vec());
}
