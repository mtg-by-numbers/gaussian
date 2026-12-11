//! Alternative cost legs past tap-untapped (CR 118.3, 118.9, 601.2b, 601.2h;
//! Issue #4073): empty (`{0}`), sacrifice, discard, life, and move (`MOVE`,
//! `MOVE_EXILE`, `EXILE_FROM_HAND`, `EXILE_FROM_GRAVEYARD`, `RETURN_FROM_GRAVEYARD`).

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code, operand};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const ELF: u16 = 2;
const FREE: u16 = 3;
const SAC: u16 = 4;
const DISC: u16 = 5;
const LIFE: u16 = 6;
const BOUNCE: u16 = 7;
const BF_EXILE: u16 = 8;
const HAND_EXILE: u16 = 9;
const GY_EXILE: u16 = 10;
const GY_RETURN: u16 = 11;

const FOUR_GREEN: Pips = [0, 0, 0, 0, 1, 0, 0, 4];
const GREEN: Pips = [0, 0, 0, 0, 1, 0, 0, 0];
const CONSTS: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const ZERO_ATOM: Atom = Atom { kind: 0, cmp: 0, value: 0, clauses: 0 };
const CREATURE_FILTER: Filter = Filter {
    atoms: [Atom { kind: atom::TYPE_ANY, cmp: cmp::EQ, value: CREATURE as i16, clauses: 0 }, ZERO_ATOM, ZERO_ATOM, ZERO_ATOM],
    atoms_n: 1,
    ..Filter::ANY
};

struct Book {
    ret: [Op; 2],
    add_g: [Op; 3],
    alts: [[Casting; 1]; 9],
}

impl Book {
    fn new() -> Self {
        let (mut ret, mut add_g) = ([Op::ZERO; 2], [Op::ZERO; 3]);
        assemble("RET", &mut ret).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_g).unwrap();
        let mk = |pips, kind, n, filter| {
            [Casting { flags: flag::ALTERNATIVE, pips, alt: Leg { kind, n, filter }, ..Default::default() }]
        };
        Self {
            ret,
            add_g,
            alts: [
                mk([0; 8], 0, 0, Filter::ANY),
                mk(GREEN, leg::SACRIFICE, 1, CREATURE_FILTER),
                mk([0; 8], leg::DISCARD, 1, CREATURE_FILTER),
                mk([0; 8], leg::LIFE, 5, Filter::ANY),
                mk(GREEN, leg::MOVE, 1, CREATURE_FILTER),
                mk([0; 8], leg::MOVE_EXILE, 1, CREATURE_FILTER),
                mk([0; 8], spell_legs::EXILE_FROM_HAND, 1, CREATURE_FILTER),
                mk([0; 8], spell_legs::EXILE_FROM_GRAVEYARD, 2, Filter::ANY),
                mk([0; 8], spell_legs::RETURN_FROM_GRAVEYARD, 1, Filter::ANY),
            ],
        }
    }

    fn elf(&self) -> Ability<'_> {
        let effect = Spell { ops: &self.add_g, consts: &CONSTS, routine: 200, ..Spell::EMPTY };
        Ability { tap: true, mana: mana_bit(false, true, false, false), effect, ..Ability::default() }
    }

    fn sorcery(&self, routine: u16) -> Spell<'_> {
        Spell { cost: FOUR_GREEN, timing: Timing::Sorcery, ops: &self.ret, regs: 1, routine, ..Spell::EMPTY }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = if matches!(card, ELF | DISC | HAND_EXILE) { CREATURE } else { 0 };
        Face { types, power: 1, toughness: 1, name: u32::from(card) + 1, ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (FREE..=GY_RETURN).contains(&card).then(|| self.sorcery(100 + card))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        ((100 + FREE)..=(100 + GY_RETURN)).contains(&r).then(|| self.sorcery(r))
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ELF && i == 0).then(|| self.elf())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> { (r == 200).then(|| self.elf()) }
    fn has_casting(&self) -> bool { true }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if (FREE..=GY_RETURN).contains(&card) { &self.alts[usize::from(card - FREE)] } else { &[] }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u32,
}

fn cast_code(slot: u16) -> u32 { code(class::CAST, cast::operand(slot, 0, 0)) }
fn pick_code(o: ObjRef) -> u32 { code(class::CHOOSE, u32::from(o.slot) + operand::OBJECT_BASE) }
fn decision(o: Outcome) -> Decision {
    match o { Outcome::Decision(d) => d, other => panic!("{other:?}") }
}

impl World {
    fn new(life: u32) -> Self {
        let mut w = Self { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), book: Book::new(), next: 300 };
        w.g.set_rng(&Xoshiro256::from_seed(17));
        let deck = [FILL; 20];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| game::start_with(cx, &Setup { decks: &decks, life, format: 0 }, Options { autopay: true }).unwrap());
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }

    fn put(&mut self, card: u16, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(0);
        self.g.slots[usize::from(o.slot)].status &= !zone::status::SICK;
        o
    }

    fn apply_armed(&mut self, d: &Decision, i: u16) -> Decision {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap();
        assert_eq!(armed.disarm(), 0);
        decision(out)
    }

    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let armed = gx_alloc::check::arm();
        let mut found = None;
        for i in 0..d.count {
            let c = self.with(|cx| {
                let f = cx.frame(d.frame).unwrap();
                gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
            });
            if c == want && found.is_none() { found = Some(i); }
        }
        assert_eq!(armed.disarm(), 0);
        found
    }

    fn main1(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut d = decision(step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap());
        for _ in 0..4000 {
            if d.kind == DecisionKind::Priority && d.seat == 0 && self.g.turn_plan.active == 0 && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1 {
                return d;
            }
            d = self.apply_armed(&d, 0);
        }
        panic!("seat 0 main1 not reached");
    }

    fn cast_picks(&mut self, spell: ObjRef, picks: &[ObjRef]) {
        let mut d = self.main1();
        let idx = self.index_of(&d, cast_code(spell.slot)).expect("castable");
        d = self.apply_armed(&d, idx);
        for &p in picks {
            assert_eq!(d.kind, DecisionKind::Choose);
            let pi = self.index_of(&d, pick_code(p)).expect("pick offered");
            d = self.apply_armed(&d, pi);
        }
        assert_eq!(d.kind, DecisionKind::Priority);
        assert_eq!(self.zone(spell), zone::stack(4));
    }

    fn uncastable(&mut self, card: u16) {
        let spell = self.put(card, zone::hand(0));
        let d = self.main1();
        assert!(self.index_of(&d, cast_code(spell.slot)).is_none());
    }

    fn zone(&self, o: ObjRef) -> u8 { self.g.slots[usize::from(o.slot)].zone }
}

/// CR 118.9: empty (`{0}`) alternative cost casts with 0 mana.
#[test]
fn free_alternative_cost_casts_without_mana() {
    let mut w = World::new(20);
    let spell = w.put(FREE, zone::hand(0));
    w.cast_picks(spell, &[]);
}

/// CR 118.3, 118.9, 601.2g, 601.2h: `{G}` + sacrifice taps the one mana
/// creature for `{G}` first and then sacrifices it.
#[test]
fn sacrifice_alternative_cost_taps_for_mana_then_sacrifices() {
    World::new(20).uncastable(SAC);
    let mut w = World::new(20);
    let (elf, spell) = (w.put(ELF, zone::battlefield(4)), w.put(SAC, zone::hand(0)));
    w.cast_picks(spell, &[elf]);
    assert_eq!(w.zone(elf), zone::graveyard(0));
}

/// CR 118.3, 118.9, 701.9a: discard never counts the spell itself.
#[test]
fn discard_alternative_cost_discards_another_card_in_hand() {
    World::new(20).uncastable(DISC);
    let mut w = World::new(20);
    let (spell, fodder) = (w.put(DISC, zone::hand(0)), w.put(ELF, zone::hand(0)));
    w.cast_picks(spell, &[fodder]);
    assert_eq!(w.zone(fodder), zone::graveyard(0));
}

/// CR 118.3, 118.9, 119.4: life checks life total at listing & announce and deducts life.
#[test]
fn life_alternative_cost_checks_life_and_deducts_on_cast() {
    World::new(4).uncastable(LIFE);
    let mut w = World::new(6);
    let spell = w.put(LIFE, zone::hand(0));
    w.cast_picks(spell, &[]);
    assert_eq!(w.g.seats[0].life, 1);

    let mut w = World::new(10);
    for _ in 0..5 { w.put(ELF, zone::battlefield(4)); }
    let spell = w.put(LIFE, zone::hand(0));
    let d = w.main1();
    let idx = w.index_of(&d, cast_code(spell.slot)).expect("both payable");
    let ask = w.apply_armed(&d, idx);
    let alt_i = w.index_of(&ask, code(class::CHOOSE, 1)).expect("alt offered");
    let after = w.apply_armed(&ask, alt_i);
    assert_eq!((after.kind, w.g.seats[0].life, w.zone(spell)), (DecisionKind::Priority, 5, zone::stack(4)));
}

/// CR 118.3, 118.9, 601.2g, 601.2h: `{G}` + bounce taps mana first; battlefield exile moves to exile.
#[test]
fn battlefield_move_alternative_costs_bounce_and_exile() {
    let mut w = World::new(20);
    let (elf, spell) = (w.put(ELF, zone::battlefield(4)), w.put(BOUNCE, zone::hand(0)));
    w.cast_picks(spell, &[elf]);
    assert_eq!(w.zone(elf), zone::hand(0));

    let mut w = World::new(20);
    let (elf, spell) = (w.put(ELF, zone::battlefield(4)), w.put(BF_EXILE, zone::hand(0)));
    w.cast_picks(spell, &[elf]);
    assert_eq!(w.zone(elf), zone::exile(4));
}

/// CR 118.3, 118.9, 400.3, 406.2: hand and graveyard move alternative costs.
#[test]
fn hand_and_graveyard_move_alternative_costs_pay() {
    World::new(20).uncastable(HAND_EXILE);
    let mut w = World::new(20);
    let (spell, pitch) = (w.put(HAND_EXILE, zone::hand(0)), w.put(ELF, zone::hand(0)));
    w.cast_picks(spell, &[pitch]);
    assert_eq!(w.zone(pitch), zone::exile(4));

    let mut w = World::new(20);
    w.put(FILL, zone::graveyard(0));
    w.uncastable(GY_EXILE);

    let mut w = World::new(20);
    let (g0, g1, spell) = (w.put(FILL, zone::graveyard(0)), w.put(FILL, zone::graveyard(0)), w.put(GY_EXILE, zone::hand(0)));
    w.cast_picks(spell, &[g0, g1]);
    assert_eq!((w.zone(g0), w.zone(g1)), (zone::exile(4), zone::exile(4)));

    let mut w = World::new(20);
    let (g0, spell) = (w.put(FILL, zone::graveyard(0)), w.put(GY_RETURN, zone::hand(0)));
    w.cast_picks(spell, &[g0]);
    assert_eq!(w.zone(g0), zone::hand(0));
}
