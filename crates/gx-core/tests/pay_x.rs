//! A resolving payment of `{X}` (CR 107.3a, 118.12, 608.2b: "unless its
//! controller pays {X}") as the engine runs it (`exec::pay`): the cost entry
//! holds a `leg::X_MANA` leg, and the engine pays the X the resolving stack
//! object announced (`cast_x`, the routine's `ctx.x`). Invented cards only:
//! "Stub Toll X" (`{0}`: pay `{X}`; if you do, draw two cards) and "Stub
//! Field" (`{T}`: add `{C}`). The routine is the ops `routine::pay` emits.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const TOLL: u16 = 2;
const FIELD: u16 = 4;
const ROUTINES: u16 = 100;
/// The mana window's "stop paying" option.
const DONE: u32 = 0xf000_0000;
const COLOURLESS: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
/// One `{X}` symbol: what `routine::pay` writes for "pays {X}".
const X_SYMBOL: [Leg; 1] = [Leg {
    kind: leg::X_MANA,
    n: 1,
    filter: Filter::ANY,
}];

/// The routine key of ability 0 of `card`.
const fn routine(card: u16) -> u16 {
    ROUTINES + card * 8
}

struct Book {
    add: [Op; 3],
    toll: [Op; 8],
    ret: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut toll = [Op::ZERO; 8];
        assemble(
            "PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nJUMP_IF_NOT r0, #4\n\
             DRAW ctx.controller, #2\nRET",
            &mut toll,
        )
        .unwrap();
        Self { add, toll, ret }
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (FIELD, 0) => Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: true,
                mana: mana_bit(false, true, false, false),
                effect: Spell {
                    ops: &self.add,
                    consts: &COLOURLESS,
                    routine: routine(card),
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
            (TOLL, 0) => Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.toll,
                    timing: Timing::Instant,
                    regs: 1,
                    routine: routine(card),
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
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
    /// The payment of the routine: key = routine | j << 15 (`exec::pay`).
    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        if key != routine(TOLL) {
            return None;
        }
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ret,
                timing: Timing::Instant,
                regs: 1,
                routine: key,
                ..Spell::EMPTY
            },
            costs: &X_SYMBOL,
            identity: 0,
            zone: 0,
        })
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

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => {
            assert!(d.count > 0, "a decision with no option: {d:?}");
            d
        }
        other => panic!("{other:?}"),
    }
}

impl World {
    /// A started game whose seats each control `cards`, in that order.
    fn new(cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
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
    fn index(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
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
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
    fn hand(&self, seat: u8) -> u32 {
        self.g.zones[zone::hand(usize::from(seat)) as usize]
            .len
            .into()
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
}

impl World {
    /// Activates the toll ability of `seat`'s permanent 0 from the priority
    /// decision `d`, sets the announced X on its stack object (what an `{X}`
    /// in its own cost would have written, CR 107.3a), and passes until a
    /// `Choose` decision or the stack is empty again.
    fn activate_with_x(&mut self, d: &Decision, x: u8) -> Decision {
        let seat = d.seat;
        let pick = self
            .index(d, code(class::ACTIVATE, operand(at(seat, 0) as u16, 0)))
            .expect("the ability is listed");
        let mut d = decision(self.apply(d, pick));
        // `{0}` is all this ability costs, so its mana window opens (CR 118.5, 601.2g).
        if d.kind == DecisionKind::Choose {
            let done = self
                .index(&d, code(class::DONE, 0))
                .expect("the pool pays {0}");
            d = decision(self.apply(&d, done));
        }
        let stack = zone::stack(4);
        let si = self
            .g
            .slots
            .iter()
            .position(|s| s.zone == stack)
            .expect("the ability is on the stack");
        self.g.slots[si].cast_x = u16::from(x);
        for _ in 0..50 {
            if d.kind == DecisionKind::Choose || self.stack_len() == 0 {
                break;
            }
            d = decision(self.apply(&d, 0));
        }
        d
    }
}

/// Pays through the mana window (one `{C}` source at a time, CR 601.2g) until
/// a priority decision with an empty stack.
fn finish(w: &mut World, mut d: Decision) -> Decision {
    for _ in 0..50 {
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return d;
        }
        // The window offers `DONE` once the pool covers the total; take it
        // then, else the first source.
        let done = (0..d.count).find(|&i| w.code(&d, i) == DONE);
        d = decision(w.apply(&d, done.unwrap_or(0)));
    }
    panic!("the payment never ended");
}

/// CR 107.3a, 118.12, 608.2b: the payment is of the X the ability's stack
/// object announced: X = 2 asks, and a yes taps exactly two of the three
/// sources and draws two cards.
#[test]
fn the_payment_is_the_announced_x() {
    let mut w = World::new(&[TOLL, FIELD, FIELD, FIELD]);
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_with_x(&d, 2);
    assert_eq!((q.kind, q.topic), (DecisionKind::Choose, Topic::YesNo));
    let yes = w.index(&q, code(class::CHOOSE, 1)).expect("yes");
    let win = decision(w.apply(&q, yes));
    assert_eq!(win.topic, Topic::Mana);
    finish(&mut w, win);
    let tapped = (1..4).filter(|&k| w.tapped(at(seat, k))).count();
    assert_eq!(tapped, 2, "{{X}} is two");
    assert_eq!(w.hand(seat), hand + 2, "paid: the effect follows");
}

/// CR 107.3a, 118.12: an X the payer cannot pay is not asked (X = 4 with
/// three sources): nothing is paid or drawn.
#[test]
fn an_x_the_payer_cannot_pay_is_not_asked() {
    let mut w = World::new(&[TOLL, FIELD, FIELD, FIELD]);
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let end = w.activate_with_x(&d, 4);
    assert_eq!(end.kind, DecisionKind::Priority, "no question was asked");
    assert_eq!(w.stack_len(), 0);
    assert!((1..4).all(|k| !w.tapped(at(seat, k))));
    assert_eq!(w.hand(seat), hand);
}

/// CR 107.3a: X = 0 is a payment of nothing: asked, and a yes taps no source.
#[test]
fn an_x_of_zero_pays_nothing() {
    let mut w = World::new(&[TOLL, FIELD]);
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_with_x(&d, 0);
    let end = if q.kind == DecisionKind::Choose {
        {
            let win = decision(w.apply(&q, 1));
            finish(&mut w, win)
        }
    } else {
        q
    };
    assert_eq!(end.kind, DecisionKind::Priority);
    assert!(!w.tapped(at(seat, 1)));
    assert_eq!(w.hand(seat), hand + 2);
}
