//! The largest X offered under cost modifiers, at four seats
//! (docs/hld/05-cast-resolve.md "X max"; CR 107.3a, 601.2f, 118.7).
//! Invented cards:
//!
//! - "Stub Blaze": {X}{R}. "Stub Surge": {X}{1}{R}. Both announce X.
//! - "Stub Night Patron": spells you cast cost {1} less.
//! - "Stub Toll Keeper": spells your opponents cast cost {1} more.
//! - "Stub Stone": `{T}`: add `{R}`.
//! - "Stub Chief": a red commander costing {1}.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_prog::costmod::{CostMod, flag};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing, mana_bit};
use gx_state::event::{EmitStore, Event, EventKind as K, designation, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

/// The deck's filler: no spell, no ability.
const FILL: u16 = 1;
const BLAZE: u16 = 2;
const SURGE: u16 = 3;
const STONE: u16 = 5;
const PATRON: u16 = 6;
const KEEPER: u16 = 8;
const CHIEF: u16 = 9;
/// The stone's mana ability routine.
const STONE_R: u16 = 40;

use gx_compile::layout::types::CREATURE;
const RED_BIT: u8 = 1 << 3;
const ADD_RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const K_RED: [u32; 1] = [ADD_RED];

/// `{R}` and `{1}{R}`; X is announced on top.
const RED: Pips = [0, 0, 0, 1, 0, 0, 0, 0];
const ONE_RED: Pips = [0, 0, 0, 1, 0, 0, 0, 1];
/// `{1}`.
const ONE: Pips = [0, 0, 0, 0, 0, 0, 0, 1];

fn modifier(flags: u16, pips: Pips) -> CostMod {
    CostMod {
        flags,
        pips,
        filter: Filter::ANY,
        ..CostMod::NONE
    }
}

struct Book {
    ret: [Op; 2],
    add: [Op; 3],
    patron: [CostMod; 1],
    keeper: [CostMod; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut one: Pips = [0; 8];
        one[GENERIC] = 1;
        Self {
            ret,
            add,
            patron: [modifier(flag::YOU, one)],
            keeper: [modifier(flag::OPPONENTS | flag::INCREASE, one)],
        }
    }
    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost = match card {
            BLAZE => RED,
            SURGE => ONE_RED,
            CHIEF => ONE,
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: 100 + card,
            x: u8::from(card != CHIEF),
            ..Spell::EMPTY
        })
    }
    fn stone(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: &K_RED,
                routine: STONE_R,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, colours) = match card {
            STONE => (1, 0),
            BLAZE | SURGE | PATRON | KEEPER | CHIEF => (CREATURE, RED_BIT),
            _ => (0, 0),
        };
        Face {
            types,
            colours,
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == STONE && i == 0).then(|| self.stone())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == STONE_R).then(|| self.stone())
    }
    fn has_cost_mods(&self) -> bool {
        true
    }
    fn cost_mods(&self, card: u16, _: u8) -> &[CostMod] {
        match card {
            PATRON => &self.patron,
            KEEPER => &self.keeper,
            _ => &[],
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    /// Permanents placed so far, per seat.
    placed: [u32; 4],
}

/// The slot of the `k`th permanent placed for `seat`.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

/// The slot of the `k`th hand card placed for `seat`.
fn in_hand(seat: u8, k: u32) -> u32 {
    480 + 10 * u32::from(seat) + k
}

fn cast_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, 0))
}

impl World {
    fn new(autopay: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            placed: [0; 4],
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    /// One row in a batch of its own; the object it names afterwards.
    fn em(&mut self, ev: impl FnOnce(u16) -> Event) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&ev(b), &[]).unwrap()
        })
    }
    /// Card `card` of `seat`, created in slot `slot` of zone `z`, under its control.
    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
        let to = pack_dest(z, Pos::Bottom);
        let o = self.em(|b| {
            Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24)
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }
    /// `seat` controls `cards` more, in that order.
    fn board(&mut self, seat: u8, cards: &[u16]) -> Vec<ObjRef> {
        let bf = zone::battlefield(4);
        cards
            .iter()
            .map(|&c| {
                let k = self.placed[usize::from(seat)];
                self.placed[usize::from(seat)] += 1;
                self.put(at(seat, k), c, seat, bf)
            })
            .collect()
    }
    /// `card` in `seat`'s hand, the `k`th.
    fn hand(&mut self, seat: u8, k: u32, card: u16) -> u32 {
        let z = zone::hand(usize::from(seat));
        u32::from(self.put(in_hand(seat, k), card, seat, z).slot)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }
    /// The index of `want` in decision `d`'s list.
    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let codes = self.codes(d);
        codes.iter().position(|&c| c == want).map(|i| i as u16)
    }
    /// The first priority decision at which a cast is offered.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority
                && self.codes(&d).iter().any(|&c| class_of(c) == class::CAST)
            {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Seat 1 holds `card` and four stones; seat 0 holds `others` (a tax, say)
/// and seat 1 `mine` (a reduction, say). The X list the cast offers, then the
/// cast at its largest X: the value, and whether the cast paid.
fn offered(card: u16, mine: &[u16], others: &[u16]) -> (u32, bool) {
    let mut w = World::new(true);
    w.board(0, others);
    let mut perms = vec![STONE; 4];
    perms.extend_from_slice(mine);
    w.board(1, &perms);
    let slot = w.hand(1, 0, card);
    let d = w.until_cast();
    assert_eq!(d.seat, 1);
    let i = w.index_of(&d, cast_code(slot)).expect("listed");
    let armed = gx_alloc::check::arm();
    let x = decision(w.apply(&d, i));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(x.kind, DecisionKind::Choose, "X is announced");
    let codes = w.codes(&x);
    assert!(codes.iter().all(|&c| class_of(c) == class::CHOOSE));
    let max = codes.len() as u32 - 1;
    assert_eq!(codes[0], code(class::CHOOSE, 0));
    assert_eq!(codes.last().copied(), Some(code(class::CHOOSE, max)));
    let armed = gx_alloc::check::arm();
    let p = decision(w.apply(&x, max as u16));
    assert_eq!(armed.disarm(), 0);
    let paid = p.kind == DecisionKind::Priority && w.g.history[1][3] == 1;
    (max, paid)
}

/// CR 107.3a: with no modifier, {X}{R} on four stones offers X up to 3.
#[test]
fn no_modifier_offers_the_plain_maximum() {
    assert_eq!(offered(BLAZE, &[], &[]), (3, true));
}

/// CR 601.2f, 118.7, 107.3: "spells you cast cost {1} less" reduces the
/// total with X counted in it as generic, so one more X is offered: {X}{1}{R}
/// 2 becomes 3, and {X}{R} (no generic but X) 3 becomes 4; the cast at the
/// new maximum pays.
#[test]
fn a_reduction_raises_the_maximum() {
    assert_eq!(offered(SURGE, &[], &[]), (2, true));
    assert_eq!(offered(SURGE, &[PATRON], &[]), (3, true));
    assert_eq!(offered(BLAZE, &[PATRON], &[]), (4, true));
}

/// CR 118.7a: "spells your opponents cast cost {1} more" lowers it: 3 becomes 2
/// for {X}{R}, and the cast at 2 pays (the old maximum, 3, did not).
#[test]
fn a_tax_lowers_the_maximum_and_the_maximum_pays() {
    assert_eq!(offered(BLAZE, &[], &[KEEPER]), (2, true));
    assert_eq!(offered(SURGE, &[], &[KEEPER]), (1, true));
}

/// The keeper's own controller is not taxed, and a reduction and a tax
/// cancel: the maximum is the plain one.
#[test]
fn a_reduction_and_a_tax_cancel() {
    assert_eq!(offered(SURGE, &[PATRON], &[KEEPER]), (2, true));
}

/// CR 107.3a, 601.2f: reductions worth two let X pass the mana the seat can
/// make. {X}{R} on four stones under two patrons: X = 5 totals {3}{R}, four
/// units, so 5 is offered (not 4) and the cast at 5 pays.
#[test]
fn two_reductions_raise_the_maximum_past_the_mana() {
    assert_eq!(offered(BLAZE, &[PATRON, PATRON], &[]), (5, true));
    assert_eq!(offered(SURGE, &[PATRON, PATRON], &[]), (4, true));
}

/// CR 903.8, 601.2f: the commander tax joins the total before the reductions.
/// A commander costing {1} with {2} tax under two patrons totals
/// 1 + 2 - 2 = {1}; with the tax after them it would be max(1 - 2, 0) + 2 =
/// {2}, which one stone cannot pay. The second cast is listed with one stone,
/// pays it, and commits.
#[test]
fn the_tax_is_taxed_before_the_reduction() {
    let mut w = World::new(true);
    w.board(1, &[STONE, PATRON, PATRON]);
    let cmd = zone::command(4);
    let c = w.put(in_hand(1, 0), CHIEF, 1, cmd);
    let mark = Event::new(K::Designate, 0)
        .with_a(c.to_u32())
        .with_c(u32::from(designation::COMMANDER) | 1 << 8);
    w.em(|_| mark);
    // The first cast has no tax: 1 - 2 is {0}, and nothing is paid.
    let d = w.until_cast();
    assert_eq!(d.seat, 1);
    let i = w.index_of(&d, cast_code(in_hand(1, 0))).expect("listed");
    let p = decision(w.apply(&d, i));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.g.history[1][3], 1, "first cast committed");
    let r = w.g.regions();
    let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
    let spell = ObjRef {
        slot: s,
        incarnation: r.slots[usize::from(s)].incarnation,
    };
    let back = pack_dest(cmd, Pos::Top);
    w.em(|b| Event::zone_move(b, spell.to_u32(), back, Cause::Effect));
    // The tax is {2} now: {1} + {2} - {2} = {1}, one stone.
    let d = w.until_cast();
    assert_eq!(d.seat, 1);
    let i = w
        .index_of(&d, cast_code(in_hand(1, 0)))
        .expect("{1} total: listed with one stone");
    let armed = gx_alloc::check::arm();
    let p = decision(w.apply(&d, i));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(p.kind, DecisionKind::Priority, "paid with one land");
    assert_eq!(w.g.history[1][3], 2, "second cast committed");
}
