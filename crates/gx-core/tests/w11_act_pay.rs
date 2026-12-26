//! An activation its sources can pay is offered, and paid through the
//! cast's mana window (05 "Mana potential", "Payment order (601.2h)"; CR
//! 602.2b, 601.2g, 601.2h, 605.3a, 734.1, 800.4a; issue #686). Invented
//! cards only: "Stub Warden" (`{1}`, sacrifice a permanent: draw), "Stub
//! Field" (`{T}`: add `{W}`), "Stub Quarry" (`{T}`: add `{C}`; `{1}`, `{T}`:
//! draw), "Stub Bog" (`{T}`: add `{G}`), "Stub Press" (`{W}{U}`: draw) and
//! "Stub Pair" (`{T}`: add `{W}`, or `{T}`: add `{U}`). Every engine call is
//! armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::{self, operand};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, cast, step,
};
use gx_core::legal::{self, arg_of, class, class_of, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const WARDEN: u16 = 2;
const FIELD: u16 = 3;
const QUARRY: u16 = 4;
const PAIR: u16 = 5;
const BOG: u16 = 6;
const PRESS: u16 = 7;
const GEM: u16 = 8;
const RITE: u16 = 9;
const FEN: u16 = 10;
const ROUTINES: u16 = 100;

const fn word(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const WHITE: [u32; 1] = [word(0)];
const BLUE: [u32; 1] = [word(1)];
const GREEN: [u32; 1] = [word(4)];
const COLOURLESS: [u32; 1] = [word(5)];

fn generic(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

const SACRIFICE: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE,
    n: 1,
    filter: Filter::ANY,
}];

const SACRIFICE_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

const LIFE: [Leg; 1] = [Leg {
    kind: gx_prog::spell_legs::LIFE_HALF,
    n: 0,
    filter: Filter::ANY,
}];

const TWO_OTHERS: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_OTHER,
    n: 2,
    filter: Filter::ANY,
}];

struct Book {
    add: [Op; 3],
    draw: [Op; 2],
    flex: bool,
}

impl Book {
    fn new(flex: bool) -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut draw = [Op::ZERO; 2];
        assemble("DRAW ctx.controller, #1\nRET", &mut draw).unwrap();
        Self { add, draw, flex }
    }
    /// A mana ability: `{T}`, add the one mana of `consts`.
    fn mana(&self, card: u16, i: u8, consts: &'static [u32]) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine: ROUTINES + card * 8 + u16::from(i),
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
    /// A stack ability: `cost`, `{T}` when `tap`, then `costs`; it draws.
    fn draw(&self, card: u16, cost: Pips, tap: bool, costs: &'static [Leg]) -> Ability<'_> {
        Ability {
            any_player: false,
            cost,
            tap,
            mana: false,
            effect: Spell {
                ops: &self.draw,
                routine: ROUTINES + card * 8,
                timing: Timing::Instant,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        }
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (WARDEN, 0) => Some(self.draw(card, generic(1), false, &SACRIFICE)),
            (FIELD, 0) => Some(self.mana(card, 0, &WHITE)),
            (QUARRY, 0) => Some(self.mana(card, 0, &COLOURLESS)),
            (QUARRY, 1) => {
                let mut a = self.draw(card, generic(1), true, &[]);
                a.effect.routine = ROUTINES + card * 8 + 1;
                Some(a)
            }
            (PAIR, 0) => Some(self.mana(card, 0, &WHITE)),
            (PAIR, 1) => Some(self.mana(card, 1, &BLUE)),
            (BOG, 0) => Some(self.mana(card, 0, &GREEN)),
            // "{T}: add {U}" and "{T}, pay 1 life: add {W}": the white one
            // costs more than `{T}`, so the window lists it whatever is owed.
            (FEN, 0) => Some(self.mana(card, 0, &BLUE)),
            (FEN, 1) => {
                let mut a = self.mana(card, 1, &WHITE);
                a.costs = &LIFE;
                Some(a)
            }
            // "Sacrifice this: add {W}" (no `{T}`).
            (GEM, 0) => {
                let mut a = self.mana(card, 0, &WHITE);
                a.tap = false;
                a.costs = &SACRIFICE_SELF;
                Some(a)
            }
            // "{1}, sacrifice two other permanents: draw".
            (RITE, 0) => Some(self.draw(card, generic(1), false, &TWO_OTHERS)),
            (PRESS, 0) => {
                let mut p = [0u8; 8];
                p[0] = 1;
                p[1] = 1;
                Some(self.draw(card, p, false, &[]))
            }
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.flex,
            ..Features::NONE
        }
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

/// The slot of card `k` of `seat`'s permanents.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

impl World {
    /// A started game whose seats each control `cards`, in that order.
    fn new(cards: &[u16], autopay: bool, flex: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(flex),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let ev = Event::zone_move(b, at(s as u8, k as u32), to, Cause::Create)
                        .with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s as u8);
            }
        }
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
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    /// The first priority decision (entry 0 is answered until one is posed).
    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority");
    }
    /// The index of `want` in `d`'s list.
    fn index(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }
    fn add_mana(&mut self, seat: u8, ty: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::AddMana, b).with_seat(seat).with_c(word(ty));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    fn pool_units(&self, seat: u8) -> u32 {
        (0..mana::CELLS)
            .map(|i| {
                u32::from(mana::count(mana::cell(
                    &self.g.seats[usize::from(seat)].mana_pool,
                    i,
                )))
            })
            .sum()
    }
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => {
            assert!(d.count > 0, "a decision with no option: {d:?}");
            d
        }
        other => panic!("{other:?}"),
    }
}

fn act(slot: u32, i: u8) -> u32 {
    code(class::ACTIVATE, operand(slot as u16, i))
}

/// The slot of a `MANA` code.
fn mana_slot(c: u32) -> u32 {
    assert_eq!(class_of(c), class::MANA);
    u32::from(activate::split(arg_of(c)).0)
}

/// CR 602.2b, 601.2g, 601.2h, 605.3a: the lockstep run's repro. An activation
/// costing `{1}` and a sacrifice, an empty pool and one untapped field: it is
/// listed, its window lists the field's mana ability and no `DONE`, and once
/// the field's mana is made the sacrifice is chosen (stage 6) and the
/// ability stands on the stack with the field tapped and the pool empty.
#[test]
fn an_activation_is_offered_and_paid_from_a_source() {
    let mut w = World::new(&[WARDEN, FIELD], false, false);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let (warden, field) = (at(seat, 0), at(seat, 1));
    assert_eq!(w.pool_units(seat), 0);
    let pick = w
        .index(&d, act(warden, 0))
        .expect("listed through the field (602.2b)");
    let win = decision(w.apply(&d, pick));
    assert_eq!((win.kind, win.topic), (DecisionKind::Choose, Topic::Mana));
    assert_eq!(win.count, 1, "the field's mana ability, no DONE");
    let c = w.code(&win, 0);
    assert_eq!(mana_slot(c), field);
    assert_eq!(w.stack_len(), 1, "the ability is proposed (602.2a)");
    let sac = decision(w.apply(&win, 0));
    assert_eq!(
        (sac.kind, sac.topic),
        (DecisionKind::Choose, Topic::Permanent),
        "no more mana to make: the sacrifice is chosen (stage 6)"
    );
    assert!(w.tapped(field));
    assert_eq!(w.pool_units(seat), 0, "the white mana paid the {{1}}");
    let p = decision(w.apply(&sac, 0));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!(w.stack_len(), 1, "the ability waits on the stack");
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2g: with a second mana ability to activate, the window is posed
/// again once the pool pays, with `DONE` after the field's ability.
#[test]
fn the_window_offers_done_once_the_pool_pays() {
    let mut w = World::new(&[WARDEN, FIELD, BOG], false, false);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let pick = w.index(&d, act(at(seat, 0), 0)).unwrap();
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.topic, Topic::Mana);
    assert_eq!(win.count, 2, "the field and the bog");
    let field = w.index(&win, code(class::MANA, operand(at(seat, 1) as u16, 0)));
    let again = decision(w.apply(&win, field.unwrap()));
    assert_eq!(again.topic, Topic::Mana);
    assert_eq!(w.code(&again, again.count - 1), code(class::DONE, 0));
    assert_eq!(again.count, 2, "the bog, then DONE");
    let sac = decision(w.apply(&again, again.count - 1));
    assert_eq!(sac.topic, Topic::Permanent);
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2g, 602.2b: with one white already in the pool the window is posed all
/// the same, with `DONE`; taken, the pool pays and the next decision is the sacrifice.
#[test]
fn a_pool_that_pays_still_poses_the_window() {
    let mut w = World::new(&[WARDEN, FIELD], false, false);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    w.add_mana(seat, 0);
    let pick = w.index(&d, act(at(seat, 0), 0)).unwrap();
    let win = decision(w.apply(&d, pick));
    assert_eq!((win.topic, win.count), (Topic::Mana, 2), "the field, then DONE");
    assert_eq!(w.code(&win, 1), code(class::DONE, 0));
    let sac = decision(w.apply(&win, 1));
    assert_eq!(
        (sac.kind, sac.topic),
        (DecisionKind::Choose, Topic::Permanent)
    );
    assert!(!w.tapped(at(seat, 1)), "the field stays untapped");
    assert_eq!(w.pool_units(seat), 0, "the pooled white paid");
    let p = decision(w.apply(&sac, 0));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2h, 602.5a: a quarry cannot tap for mana to pay its own `{T}`.
/// Alone it is not offered its `{1}, {T}` ability; with a field it is, the
/// window lists the field only, and the quarry is tapped by the cost.
#[test]
fn a_source_with_tap_in_its_cost_does_not_pay_for_itself() {
    let mut w = World::new(&[QUARRY], false, false);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let q = at(d.seat, 0);
    assert_eq!(w.index(&d, act(q, 1)), None, "it cannot pay both");
    assert!(
        w.index(&d, code(class::MANA, operand(q as u16, 0)))
            .is_some()
    );
    assert_eq!(armed.disarm(), 0);

    let mut w = World::new(&[QUARRY, FIELD], false, false);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let (q, field) = (at(seat, 0), at(seat, 1));
    let pick = w.index(&d, act(q, 1)).expect("listed with a second source");
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.topic, Topic::Mana);
    assert_eq!(win.count, 1, "the field only, never the quarry");
    assert_eq!(mana_slot(w.code(&win, 0)), field);
    let p = decision(w.apply(&win, 0));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(w.tapped(field) && w.tapped(q));
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2g, 601.2h with the game option: no window, the field is tapped by
/// the rule, never the quarry, and the final state is the manual answer's.
#[test]
fn automatic_payment_never_taps_the_reserved_source() {
    let mut w = World::new(&[QUARRY, FIELD], true, false);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let (q, field) = (at(seat, 0), at(seat, 1));
    let pick = w.index(&d, act(q, 1)).unwrap();
    let p = decision(w.apply(&d, pick));
    assert_eq!(
        (p.kind, p.seat),
        (DecisionKind::Priority, seat),
        "no window"
    );
    assert!(w.tapped(field) && w.tapped(q));
    assert_eq!(w.pool_units(seat), 0);
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);

    // The warden case: the field is tapped by the rule, no window, then the
    // sacrifice (stage 6).
    let mut w = World::new(&[WARDEN, FIELD], true, false);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let pick = w.index(&d, act(at(seat, 0), 0)).unwrap();
    let sac = decision(w.apply(&d, pick));
    assert_eq!(sac.topic, Topic::Permanent, "no Topic::Mana decision");
    assert!(w.tapped(at(seat, 1)));
    let p = decision(w.apply(&sac, 0));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2g, 605.3a: `{W}{U}` from two lands that each add white or blue.
/// With one tapped for white, the other owes blue: its white ability would
/// leave the window stuck, so the window does not list it.
#[test]
fn the_second_land_lists_only_the_colour_still_owed() {
    let mut w = World::new(&[PRESS, PAIR, PAIR, BOG], false, true);
    let d = w.priority();
    let seat = d.seat;
    let armed = gx_alloc::check::arm();
    let pick = w.index(&d, act(at(seat, 0), 0)).expect("listed: W and U");
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.topic, Topic::Mana);
    let ability = |land: u32, i: u8| code(class::MANA, operand(at(seat, land) as u16, i));
    // Either land may pay either colour while the other is untapped.
    for (land, i) in [(1, 0), (1, 1), (2, 0), (2, 1)] {
        assert!(w.index(&win, ability(land, i)).is_some(), "{land} {i}");
    }
    let i = w.index(&win, ability(1, 0)).expect("white from the first");
    let win = decision(w.apply(&win, i));
    assert_eq!(win.topic, Topic::Mana);
    assert_eq!(w.index(&win, ability(2, 0)), None, "white: a dead end");
    let i = w.index(&win, ability(2, 1)).expect("blue from the second");
    // The bog is still untapped, so the window is posed once more: `DONE`.
    let win = decision(w.apply(&win, i));
    let done = w.index(&win, code(class::DONE, 0)).expect("the pool pays");
    let p = decision(w.apply(&win, done));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2h, 734.1: `{W}{U}` from a land that adds white or blue and one
/// that adds blue, or white at the cost of 1 life. The first is tapped for
/// white. The second for white too would lose the payment, so the window does
/// not list it (CR 601.2g); here its tap and the life happen all the same, and
/// the window is stuck. It offers `DONE ABANDON`, which rolls the whole
/// activation back: both lands untapped, the pool empty, the life back,
/// nothing on the stack, and the seat has priority again.
#[test]
fn a_stuck_window_abandons_the_whole_activation() {
    let mut w = World::new(&[PRESS, PAIR, FEN, BOG], false, true);
    let d = w.priority();
    let seat = d.seat;
    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();
    let pick = w.index(&d, act(at(seat, 0), 0)).expect("listed: W and U");
    let mut win = decision(w.apply(&d, pick));
    assert_eq!(win.topic, Topic::Mana);
    let white = |land, i| code(class::MANA, operand(at(seat, land) as u16, i));
    let i = w
        .index(&win, white(1, 0))
        .expect("the land's white ability");
    win = decision(w.apply(&win, i));
    assert_eq!(w.index(&win, white(2, 1)), None, "it loses the payment");
    let fen = gx_state::store::ObjRef {
        slot: at(seat, 2) as u16,
        incarnation: w.g.slots[at(seat, 2) as usize].incarnation,
    }
    .to_u32();
    w.with(|cx| {
        let b = cx.batch().unwrap();
        cx.emit_with(&Event::lose_life(b, seat, 1, fen), &[])
            .unwrap();
        cx.emit_with(&Event::tap(b, fen), &[]).unwrap();
    });
    w.g.control.flags &= !gx_state::event::emit::DECISION_PENDING;
    legal::clear_tag(&mut w.x.legal_tag);
    win = decision(w.step());
    assert_eq!(win.topic, Topic::Mana, "stuck, with the bog left");
    let i = w
        .index(&win, code(class::DONE, cast::ABANDON))
        .expect("a way out of the window");
    assert_eq!(
        w.index(&win, code(class::DONE, 0)),
        None,
        "the pool cannot pay"
    );
    let p = decision(w.apply(&win, i));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert!(!w.tapped(at(seat, 1)) && !w.tapped(at(seat, 2)));
    assert_eq!(w.pool_units(seat), 0);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == *snap, "the store is byte for byte as it was");
}

/// CR 800.4a: a seat that leaves while the window is open has its
/// activation withdrawn as any marked `Activate` frame; the game goes on
/// without asking it.
#[test]
fn a_seat_that_leaves_with_the_window_open_withdraws_the_activation() {
    let mut w = World::new(&[WARDEN, FIELD], false, false);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let pick = w.index(&d, act(at(seat, 0), 0)).unwrap();
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.topic, Topic::Mana);
    assert_eq!(w.with(|cx| game::leave(cx, 1 << seat)), Ok(true));
    let mut o = w.step();
    for _ in 0..40 {
        let Outcome::Decision(x) = o else { break };
        assert_ne!(x.answerer, seat, "a left seat is asked");
        assert_ne!(x.topic, Topic::Mana, "the window is gone");
        o = w.apply(&x, 0);
    }
    assert_eq!(w.stack_len(), 0, "the activation is withdrawn");
    assert_eq!(armed.disarm(), 0);
}

/// CR 602.2b, 601.2h: `{1}` and two other permanents sacrificed, a field and
/// a gem ("sacrifice this: add `{W}`") as the only other permanents. The
/// gem is both a mana source and one of the two candidates, so the window
/// never offers it (once sacrificed the leg is short); the field is
/// offered, and the sacrifice is then chosen from both. No decision on the
/// way has no option.
#[test]
fn a_source_a_chosen_leg_needs_is_not_in_the_window() {
    let mut w = World::new(&[RITE, FIELD, GEM], false, false);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let (rite, field, gem) = (at(seat, 0), at(seat, 1), at(seat, 2));
    let pick = w.index(&d, act(rite, 0)).expect("listed through the field");
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.topic, Topic::Mana);
    assert_eq!(win.count, 1, "the field only, never the gem");
    assert_eq!(mana_slot(w.code(&win, 0)), field);
    assert_eq!(
        w.index(&win, code(class::MANA, operand(gem as u16, 0))),
        None
    );
    let first = decision(w.apply(&win, 0));
    assert_eq!(first.topic, Topic::Permanent, "pool pays: the sacrifice");
    assert_eq!(first.count, 2, "the field and the gem");
    let second = decision(w.apply(&first, 0));
    assert_eq!(second.topic, Topic::Permanent);
    assert_eq!(second.count, 1);
    let p = decision(w.apply(&second, 0));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!(w.stack_len(), 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 602.2b, 601.2h, 734.1: a leg with fewer candidates than it still needs
/// at stage 6 fails the payment: the activation rolls back (the field
/// untapped, nothing on the stack, priority again) and no decision has no
/// option. The gem leaves between the window and stage 6.
#[test]
fn a_chosen_leg_with_too_few_candidates_rolls_the_activation_back() {
    let mut w = World::new(&[RITE, FIELD, GEM], false, false);
    let d = w.priority();
    let seat = d.seat;
    let (rite, field, gem) = (at(seat, 0), at(seat, 1), at(seat, 2));
    let pick = w.index(&d, act(rite, 0)).unwrap();
    let win = decision(w.apply(&d, pick));
    assert_eq!(win.topic, Topic::Mana);
    let obj = gx_state::store::ObjRef {
        slot: gem as u16,
        incarnation: w.g.slots[gem as usize].incarnation,
    };
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
        let ev = Event::zone_move(b, obj.to_u32(), to, Cause::Sacrifice);
        cx.emit_with(&ev, &[]).unwrap();
    });
    let p = decision(w.apply(&win, 0));
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, seat));
    assert_eq!(w.stack_len(), 0);
    assert!(!w.tapped(field), "the whole activation is rolled back");
}
