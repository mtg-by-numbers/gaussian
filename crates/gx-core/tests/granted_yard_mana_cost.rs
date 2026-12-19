//! An activated ability a static grants to the creature cards in its
//! controller's graveyard, whose cost is the mana cost of the card that has it
//! (leg `MANA_COST_OF_SOURCE`; CR 113.6b, 613.1f, 602.2, 602.2b, 601.2f,
//! 118.6, 107.3g, 107.4e, 107.4f). Invented cards on a hand-built program.

gx_alloc::install!();

use gx_compile::filter::{self as cf, Site, Subtypes};
use gx_compile::layout::types::{CREATURE, SORCERY};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_ir::filter::{CardType, Filter as IrFilter, Relation, Zone as IrZone};
use gx_prog::filter as pf;
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, FlexPip, Leg, Pips, Spell};
use gx_prog::spell_legs::MANA_COST_OF_SOURCE;
use gx_state::event::{EmitStore, Event, EventKind as K, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op as PartOp, Part, Program, Rel, Static, layer};

const DECK: [u16; 20] = [1; 20];
/// A creature whose static grants the ability.
const GRANTER: u16 = 2;
/// `{2}{B}`.
const PLAIN: u16 = 3;
/// `{X}{X}{G}`.
const XCARD: u16 = 4;
/// `{1}{W/U}`.
const HYBRID: u16 = 5;
/// `{1}{B/P}`.
const PHYREX: u16 = 6;
/// No mana cost (CR 118.6).
const NO_COST: u16 = 7;
/// A sorcery card: outside the grant's scope.
const SORC: u16 = 8;
const R_STATIC: u16 = 50;
const R_GRANT: u16 = 100;
/// `gx_compile::cycling::{GRAVEYARD, GRANTED}`.
const YARD_GRANTED: u8 = 2 | 1 << 4;
const LEGS: [Leg; 1] = [Leg { kind: MANA_COST_OF_SOURCE, n: 0, filter: pf::Filter::ANY }];
const HYB: [FlexPip; 1] = [FlexPip::hybrid(0, 1)];
const PHY: [FlexPip; 1] = [FlexPip::phyrexian(2)];
const STATICS: [Static; 1] = [Static { routine: R_STATIC, parts: 1, zones: 0 }];

/// W U B R G C S generic.
const fn pips(c: [u8; 8]) -> Pips {
    c
}

struct Book {
    ret: [Op; 1],
    scope: pf::Filter,
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 1];
        assemble("RET", &mut ret).unwrap();
        // CR 611.3a: the creature cards in its controller's graveyard.
        let f = IrFilter::AllOf(vec![
            IrFilter::Zone(IrZone::Graveyard),
            IrFilter::Type(CardType::Creature),
            IrFilter::Owner(Relation::You),
        ]);
        let scope = cf::compile(&f, Site::Static, &Subtypes::default()).unwrap();
        assert!(scope.reads_zone());
        Self { ret, scope }
    }
}

#[rustfmt::skip]
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let z = Face::default();
        match c {
            SORC => Face { types: SORCERY, ..z },
            NO_COST => Face { types: CREATURE, power: 1, toughness: 1, no_cost: true, ..z },
            GRANTER..=NO_COST => Face { types: CREATURE, power: 2, toughness: 2, ..z },
            _ => z,
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let (cost, x) = match c {
            GRANTER => (pips([0, 0, 1, 0, 0, 0, 0, 5]), 0),
            PLAIN => (pips([0, 0, 1, 0, 0, 0, 0, 2]), 0),
            XCARD => (pips([0, 0, 0, 0, 1, 0, 0, 0]), 2),
            HYBRID | PHYREX => (pips([0, 0, 0, 0, 0, 0, 0, 1]), 0),
            NO_COST | SORC => ([0; 8], 0),
            _ => return None,
        };
        Some(Spell { cost, x, ..Spell::EMPTY })
    }
    fn statics(&self, c: u16, _: u8) -> &[Static] { if c == GRANTER { &STATICS } else { &[] } }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        (r == R_STATIC && i == 0).then_some(Part {
            ext: 0, layer: layer::L6, op: PartOp::GrantActivated, arg: u64::from(R_GRANT), p: 0, t: 0,
            from_regs: false, cda: false, filter: Filter { types_any: CREATURE, ctl: Rel::Any, ..Filter::default() },
        })
    }
    fn has_part_filters(&self) -> bool { true }
    fn part_filter(&self, r: u16, _: u8) -> Option<&pf::Filter> { (r == R_STATIC).then_some(&self.scope) }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == R_GRANT).then(|| Ability {
            effect: Spell { ops: &self.ret, routine: R_GRANT, ..Spell::EMPTY }, costs: &LEGS, zone: YARD_GRANTED, ..Ability::default()
        })
    }
    // `has_hand_abilities` holds whenever `has_graveyard_abilities` does, granted rows too: the listing reads it alone.
    fn has_hand_abilities(&self) -> bool { true }
    fn has_graveyard_abilities(&self) -> bool { true }
    fn has_flex_pips(&self) -> bool { true }
    fn flex_pips(&self, c: u16, _: u8) -> &[FlexPip] {
        match c { HYBRID => &HYB, PHYREX => &PHY, _ => &[] }
    }
}

struct W { g: Box<n4::Store>, d: Box<n4::Derived>, x: Box<Scratch>, book: Book, next: u32 }

#[rustfmt::skip]
impl W {
    /// Seat `p`'s main-phase priority with the granter on its battlefield,
    /// and the cards `yard` in `p`'s graveyard.
    fn setup<const N: usize>(yard: [u16; N]) -> (Self, Decision, ObjRef, [ObjRef; N]) {
        let mut w = Self { g: Box::new(n4::Store::EMPTY), d: Box::new(n4::Derived::ZERO), x: Box::new(Scratch::ZERO), book: Book::new(), next: 300 };
        w.g.set_rng(&Xoshiro256::from_seed(11));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| game::start(cx, &Setup { decks: &decks, life: 20, format: 0 }).unwrap());
        let Outcome::Decision(mut d) = step::<NoJournal, (), n4::Store, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut Env::new(&mut StoreRng, &w.book, &mut *w.x)).unwrap() else { panic!() };
        while !(d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == 1) { d = w.apply(d, 0); }
        let s = d.seat;
        let granter = w.put(GRANTER, zone::battlefield(4), s);
        let cards = yard.map(|c| w.put(c, zone::graveyard(usize::from(s)), s));
        while !(d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == 3) { d = w.apply(d, 0); }
        (w, d, granter, cards)
    }
    fn with<T>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), n4::Store, StoreRng>) -> T) -> T {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut (), &mut env))
    }
    fn apply(&mut self, d: Decision, i: u16) -> Decision {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.book, &mut *self.x);
        let Outcome::Decision(n) = apply::<NoJournal, (), n4::Store, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap() else { panic!() };
        n
    }
    fn codes(&mut self, d: Decision) -> Vec<u32> {
        let n = self.with(|cx| { let f = cx.frame(d.frame).unwrap(); gx_core::legal::fill(cx, f, d.kind) });
        self.x.legal[..n as usize].to_vec()
    }
    fn put(&mut self, card: u16, z: u8, owner: u8) -> ObjRef {
        let id = self.next;
        self.next += 1;
        let o = self.with(|cx| { let b = cx.batch().unwrap(); cx.emit_with(&Event::zone_move(b, id, pack_dest(z, Pos::Bottom), Cause::Create).with_b(u32::from(card) | u32::from(owner) << 24), &[]).unwrap() });
        self.g.slots[usize::from(o.slot)].set_controller(owner);
        o
    }
    /// Adds `n` mana of type `ty` (0..5 W U B R G, 5 colourless) to `seat`'s pool.
    fn mana(&mut self, seat: u8, ty: u8, n: u8) {
        self.with(|cx| { let b = cx.batch().unwrap(); cx.emit_with(&Event::new(K::AddMana, b).with_seat(seat).with_c(mana::word(mana::key(0, ty, mana::GENERIC), n)), &[]).unwrap(); });
    }
    fn exile(&mut self, o: ObjRef) {
        self.with(|cx| { let b = cx.batch().unwrap(); cx.emit_with(&Event::zone_move(b, o.to_u32(), pack_dest(zone::exile(4), Pos::Top), Cause::Exile), &[]).unwrap(); });
    }
    /// Answers priority `d` by activating the granted ability of `o`, as the
    /// priority frame's resume does (the decision was posed before the mana
    /// was added), and runs to the next decision.
    fn activate(&mut self, d: Decision, o: ObjRef) -> Decision {
        assert!(self.codes(d).contains(&act(o)), "listed");
        self.with(|cx| { cx.answer(d.frame, 0).unwrap(); gx_core::control::activate::begin(cx, d.seat, o.slot, 0).unwrap() });
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.book, &mut *self.x);
        let Outcome::Decision(n) = step::<NoJournal, (), n4::Store, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap() else { panic!() };
        n
    }
    fn pool(&mut self, seat: u8) -> u32 { gx_core::mana::pool(&mut *self.g, seat).iter().map(|&c| u32::from(mana::count(c))).sum() }
    fn life(&mut self, seat: u8) -> i32 { self.g.seats[usize::from(seat)].life }
    fn stack(&mut self) -> usize { let r = self.g.regions(); zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len() }
    fn pick(&mut self, d: Decision, want: u32) -> Decision {
        let i = self.codes(d).iter().position(|&c| c == want).unwrap_or_else(|| panic!("{want:#x} not offered"));
        self.apply(d, i as u16)
    }
    /// Answers every announcement with the option `choose` picks among those
    /// offered, until priority returns.
    fn finish(&mut self, mut d: Decision, choose: impl Fn(&[u32]) -> u32) -> Decision {
        for _ in 0..16 {
            if d.kind == DecisionKind::Priority { return d; }
            let cs = self.codes(d);
            let c = choose(&cs);
            d = self.pick(d, c);
        }
        panic!("no priority");
    }
}

/// The granted ability of the card in `slot` (it prints none: index 0).
fn act(o: ObjRef) -> u32 {
    code(class::ACTIVATE, gx_core::control::activate::operand(o.slot, 0))
}

#[test]
fn a_graveyard_card_is_granted_the_ability_at_its_own_mana_cost() {
    let (mut w, p, _, [plain, sorc]) = W::setup([PLAIN, SORC]);
    let s = p.seat;
    // CR 602.2b, 118.3: nothing in the pool pays {2}{B}.
    assert!(!w.codes(p).contains(&act(plain)));
    // One mana short of {2}{B} (CR 601.2f, 601.2h).
    w.mana(s, 2, 1);
    w.mana(s, 5, 1);
    assert!(!w.codes(p).contains(&act(plain)), "one mana short");
    w.mana(s, 5, 2);
    let cs = w.codes(p);
    assert!(cs.contains(&act(plain)), "the grant lists it (CR 113.6b, 613.1f)");
    assert!(!cs.contains(&act(sorc)), "a sorcery card is outside the scope");
    assert_eq!(cs.iter().filter(|&&c| class_of(c) == class::ACTIVATE).count(), 1);
    // Activating pays exactly {2}{B}: one of the four mana is left.
    let d = w.activate(p, plain);
    let d = w.finish(d, |cs| cs[0]);
    assert_eq!(d.seat, s);
    assert_eq!(w.stack(), 1);
    assert_eq!(w.pool(s), 1);
}

#[test]
fn the_grant_ends_when_its_source_leaves() {
    let (mut w, p, granter, [plain]) = W::setup([PLAIN]);
    w.mana(p.seat, 2, 1);
    w.mana(p.seat, 5, 2);
    assert!(w.codes(p).contains(&act(plain)));
    w.exile(granter);
    // CR 611.3a, 613.1f: the static is gone with its source.
    assert!(!w.codes(p).contains(&act(plain)));
}

#[test]
fn x_in_the_source_cost_counts_zero() {
    // CR 107.3g: {X}{X}{G} is paid as {G}, and no X is announced.
    let (mut w, p, _, [xc]) = W::setup([XCARD]);
    assert!(!w.codes(p).contains(&act(xc)));
    w.mana(p.seat, 4, 1);
    let d = w.activate(p, xc);
    let d = w.finish(d, |_| panic!("no announcement for X"));
    assert_eq!((d.kind, w.stack(), w.pool(p.seat)), (DecisionKind::Priority, 1, 0));
}

#[test]
fn a_hybrid_symbol_of_the_source_is_announced() {
    // CR 107.4e, 601.2b via 602.2b: {1}{W/U} with {U} and {1}: only the U half pays.
    let (mut w, p, _, [h]) = W::setup([HYBRID]);
    w.mana(p.seat, 1, 1);
    assert!(!w.codes(p).contains(&act(h)), "one mana short of {{1}}{{W/U}}");
    w.mana(p.seat, 5, 1);
    let d = w.activate(p, h);
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(w.codes(d), vec![code(class::CHOOSE, 1)], "only the blue half is payable");
    let d = w.finish(d, |cs| cs[0]);
    assert_eq!((w.stack(), w.pool(p.seat)), (1, 0));
    assert_eq!(d.kind, DecisionKind::Priority);
}

#[test]
fn a_phyrexian_symbol_of_the_source_may_be_paid_with_life() {
    // CR 107.4f, 118.13, 119.4: {1}{B/P} with {1} only: 2 life pays the symbol.
    let (mut w, p, _, [ph]) = W::setup([PHYREX]);
    let life = w.life(p.seat);
    w.mana(p.seat, 5, 1);
    let d = w.activate(p, ph);
    assert_eq!(w.codes(d), vec![code(class::CHOOSE, 1)], "only the life option pays");
    w.finish(d, |cs| cs[0]);
    assert_eq!((w.stack(), w.pool(p.seat), w.life(p.seat)), (1, 0, life - 2));
}

#[test]
fn a_card_with_no_mana_cost_is_never_offered_the_ability() {
    // CR 118.6: a cost that is the mana cost of an object with none cannot be paid.
    let (mut w, p, _, [nc, plain]) = W::setup([NO_COST, PLAIN]);
    w.mana(p.seat, 2, 1);
    w.mana(p.seat, 5, 5);
    let cs = w.codes(p);
    assert!(!cs.contains(&act(nc)));
    assert!(cs.contains(&act(plain)), "a card with a mana cost still is");
}

#[test]
fn another_seats_graveyard_card_gets_nothing() {
    // CR 404.1, 602.2: the grant reaches its controller's own graveyard, and a
    // seat lists only its own graveyard's abilities.
    let (mut w, p, _, []) = W::setup([]);
    let other = (p.seat + 1) % 4;
    let theirs = w.put(PLAIN, zone::graveyard(usize::from(other)), other);
    w.mana(p.seat, 2, 1);
    w.mana(p.seat, 5, 2);
    assert!(!w.codes(p).contains(&act(theirs)));
}
