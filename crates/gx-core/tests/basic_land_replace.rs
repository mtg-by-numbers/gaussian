//! CR 305.6 / 305.7 in `gx-core`: activating intrinsic Mountain mana, flexible
//! potential on multi-basic replacement without `Features::flex_mana`, and CR 614.12
//! entering-tapped suppression under basic-land replacement.

gx_alloc::install!();

use gx_compile::layout::types::{ENCHANTMENT, LAND};
use gx_core::act::{self, Acted};
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_core::mana;
use gx_prog::enter::{self, Entry};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Spell};
use gx_state::event::{Event, EventKind, emit, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op as CeOp, Part, Program, Rel, Static, layer};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const G_CONST: [u32; 1] = [unit::word(unit::key(0, 4, unit::GENERIC), 1)];
const DECK: [u16; 20] = [1; 20];
const S: [[Static; 1]; 2] = [
    [Static { routine: 10, parts: 1, zones: 0 }],
    [Static { routine: 11, parts: 1, zones: 0 }],
];

struct Book([Op; 3]);
impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut ops).unwrap();
        Self(ops)
    }
    fn green_ab(&self) -> Ability<'_> {
        Ability { tap: true, mana: true, effect: Spell { ops: &self.0[..2], consts: &G_CONST, routine: 20, ..Spell::EMPTY }, ..Ability::default() }
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face { Face { types: match c { 1 | 2 => LAND, 3 | 4 => ENCHANTMENT, _ => 0 }, ..Face::default() } }
    fn subtype_types(&self, id: u16) -> u16 { if (1..=5).contains(&id) { LAND } else { 0 } }
    fn basic_land_subtypes(&self) -> [u16; 5] { [1, 2, 3, 4, 5] }
    fn statics(&self, c: u16, _: u8) -> &[Static] { match c { 3 => &S[0], 4 => &S[1], _ => &[] } }
    fn part(&self, r: u16, p: u8) -> Option<Part> {
        let arg = match (r, p) { (10, 0) => 4, (11, 0) => 1 | (4 << 16) | (5 << 32), _ => return None };
        Some(Part { ext: 0, layer: layer::L4, op: CeOp::SetSubtypes, arg, p: 0, t: 0, from_regs: false, cda: false, filter: Filter { types_any: LAND, ctl: Rel::Any, ..Filter::default() } })
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> { (c == 1 && i == 0).then(|| self.green_ab()) }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> { (r == 20).then(|| self.green_ab()) }
    fn has_entries(&self) -> bool { true }
    fn entry(&self, c: u16, _: u8) -> Entry { if c == 2 { Entry { flags: enter::flags::TAPPED, ..Entry::NONE } } else { Entry::NONE } }
}

fn world() -> (Box<St>, Box<Dv>, Box<Scratch>, Book) {
    let (mut g, mut d, mut x, book) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO), Book::new());
    g.set_rng(&Xoshiro256::from_seed(7));
    let (decks, mut src, mut log) = ([&DECK[..]; 4], StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    game::start(&mut Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env), &Setup { decks: &decks, life: 20, format: 0 }).unwrap();
    (g, d, x, book)
}
fn spawn(g: &mut St, d: &mut Dv, card: u16, to_zone: u8) -> u16 {
    let slot = gx_state::free_scan::first_set_from(&g.free, 0, g.slots.len()).unwrap() as u16;
    let ev = Event::new(EventKind::ZoneMove, 0).with_a(ObjRef { slot, incarnation: 0 }.to_u32())
        .with_b(u32::from(card)).with_c(pack_dest(to_zone, Pos::Bottom)).with_cause(Cause::Create as u8);
    emit::emit::<J, (), St>(g, d, &mut (), &ev, &[]).unwrap();
    slot
}

#[test]
fn replaced_land_activates_mountain_mana_and_tri_potential_and_enters_untapped() {
    let (mut g, mut d, mut x, book) = world();
    let bf = zone::battlefield(n4::N);
    let (land, _, mut src) = (spawn(&mut g, &mut d, 1, bf), spawn(&mut g, &mut d, 3, bf), StoreRng);
    let dec = loop {
        let mut env = Env::new(&mut src, &book, &mut *x);
        let Outcome::Decision(dec) = step::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap() else { panic!() };
        if dec.kind == DecisionKind::Priority && dec.seat == 0 { break dec; }
        let _ = apply::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let list: Vec<u32> = {
        let (mut log, mut env) = ((), Env::new(&mut src, &book, &mut *x));
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let f = cx.frame(dec.frame).unwrap();
        (0..u32::from(dec.count)).filter_map(|i| legal::nth(&mut cx, f, dec.kind, i)).collect()
    };
    assert!(!list.contains(&code(class::MANA, activate::operand(land, 0))));
    let idx = list.iter().position(|&c| c == code(class::MANA, activate::operand(land, 1))).unwrap() as u16;
    apply::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut Env::new(&mut src, &book, &mut *x), dec.tag, idx).unwrap();
    assert_ne!(g.slots[usize::from(land)].status & status::TAPPED, 0);
    let pool = mana::pool(&mut *g, 0);
    assert!(mana::plan(&pool, &[0, 0, 0, 1, 0, 0, 0, 0], u128::MAX).is_some());
    assert!(mana::plan(&pool, &[0, 0, 0, 0, 1, 0, 0, 0], u128::MAX).is_none());

    // Entering tapped land enters untapped under Mountain replacement (CR 614.12 + 305.7).
    let slot = spawn(&mut g, &mut d, 2, zone::hand(0));
    let enter = Event::new(EventKind::ZoneMove, 0).with_a(g.obj(slot).unwrap().to_u32())
        .with_c(pack_dest(bf, Pos::Bottom)).with_cause(Cause::Play as u8);
    let mut pcx = PullCx::new(&book, &mut *x);
    assert!(matches!(act::act::<J, (), St>(&mut *g, &mut *d, &mut (), &mut pcx, &[enter], &[], &[]).unwrap(), Acted::Done { .. }));
    assert_eq!(g.slots[usize::from(slot)].status & status::TAPPED, 0);

    // Multi-basic replacement yields flexible W/R/G potential without Features::flex_mana.
    let (mut g2, mut d2, mut x2, book2) = world();
    assert!(!book2.features().flex_mana);
    spawn(&mut g2, &mut d2, 1, bf);
    spawn(&mut g2, &mut d2, 4, bf);
    let (mut log, mut env) = ((), Env::new(&mut src, &book2, &mut *x2));
    let sup = activate::potential(&mut Ctx::<J, (), St, StoreRng>::new(&mut *g2, &mut *d2, &mut log, &mut env), 0);
    for pips in [[1, 0, 0, 0, 0, 0, 0, 0], [0, 0, 0, 1, 0, 0, 0, 0], [0, 0, 0, 0, 1, 0, 0, 0]] {
        assert!(mana::pays(&sup, &pips, u128::MAX));
    }
    assert!(!mana::pays(&sup, &[0, 1, 0, 0, 0, 0, 0, 0], u128::MAX));
}
