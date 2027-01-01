//! Energy paid as an instruction resolves (CR 107.14, 118.12, 118.3, 107.1b; D6):
//! the ask and pay ops of `gx-compile`'s `routine::pay` and `routine::pay_any`
//! over `PAY_ENERGY` legs, as the engine runs them (`exec::pay`,
//! `activate::costs::energy`). Invented cards only: "Stub Toll" (`{0}`: you may
//! pay two energy; if you do, draw two cards), "Stub Scale" (`{0}`: you may pay
//! any amount of energy; draw that many cards) and "Stub Field" (`{T}`: add
//! `{C}`). Four seats; every engine call is armed with zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step,
};
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana, open_mark, rollback};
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
const SCALE: u16 = 3;
const FIELD: u16 = 4;
const PAIR: u16 = 5;
const ROUTINES: u16 = 100;
const COLOURLESS: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
const ENERGY_TWO: [Leg; 1] = [Leg {
    kind: spell_legs::PAY_ENERGY,
    n: 2,
    filter: Filter::ANY,
}];
const ENERGY_ONE: [Leg; 1] = [Leg {
    kind: spell_legs::PAY_ENERGY,
    n: 1,
    filter: Filter::ANY,
}];

fn generic(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

/// The routine key of ability 0 of `card`.
const fn routine(card: u16) -> u16 {
    ROUTINES + card * 8
}

struct Book {
    add: [Op; 3],
    toll: [Op; 8],
    scale: [Op; 8],
    ret: [Op; 2],
}

fn text(t: &str) -> [Op; 8] {
    let mut o = [Op::ZERO; 8];
    assemble(t, &mut o).unwrap();
    o
}

impl Book {
    fn new() -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        // The ask and pay ops, then "if paid, draw two".
        let toll = text(
            "PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nJUMP_IF_NOT r0, #4\n\
             DRAW ctx.controller, #2\nRET",
        );
        // The any-amount ask (any | scale | count in r1), the "paid at all"
        // test, the pay, the amount (the count times 1 or 0), then the draw.
        let ask = 4096 | 8192 | 1 << 8;
        let pay = 16 | 8192 | 1 << 8;
        let scale = text(&format!(
            "PAY_COST r0, #{ask}, #0\nLE r0, #1, r1\nPAY_COST r0, #{pay}, #0\n\
             MUL r2, r1, r0\nDRAW ctx.controller, r2\nRET"
        ));
        Self { add, toll, scale, ret }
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
            (TOLL | SCALE | PAIR, 0) => Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: if card == SCALE { &self.scale } else { &self.toll },
                    timing: Timing::Instant,
                    regs: 3,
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
    /// The payment of each routine: key = routine | j << 15 (`exec::pay`).
    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        let (cost, costs): (Pips, &'static [Leg]) = match key {
            k if k == routine(TOLL) => ([0; 8], &ENERGY_TWO),
            k if k == routine(SCALE) => ([0; 8], &ENERGY_ONE),
            // Energy and two generic mana: the window can be abandoned.
            k if k == routine(PAIR) => (generic(2), &ENERGY_TWO),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost,
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ret,
                timing: Timing::Instant,
                regs: 1,
                routine: key,
                ..Spell::EMPTY
            },
            costs,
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
    fn new(cards: &[u16], energy: u16) -> Self {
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
            w.g.seats[s as usize].energy = energy;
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
    /// Activates ability 0 of `seat`'s permanent `k` from the priority
    /// decision `d` and passes until a `Choose` decision (the payment's
    /// question) or the stack is empty again.
    fn activate_and_pass(&mut self, d: &Decision, k: u32) -> Decision {
        let seat = d.seat;
        let pick = self
            .index(d, code(class::ACTIVATE, operand(at(seat, k) as u16, 0)))
            .expect("the ability is listed");
        let mut d = decision(self.apply(d, pick));
        // `{0}` is all this ability costs, so its mana window opens (CR 118.5, 601.2g).
        if d.kind == DecisionKind::Choose {
            let done = self
                .index(&d, code(class::DONE, 0))
                .expect("the pool pays {0}");
            d = decision(self.apply(&d, done));
        }
        for _ in 0..50 {
            if d.kind == DecisionKind::Choose || self.stack_len() == 0 {
                break;
            }
            d = decision(self.apply(&d, 0));
        }
        d
    }
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
    fn hand(&self, seat: u8) -> u32 {
        self.g.zones[zone::hand(usize::from(seat)) as usize]
            .len
            .into()
    }
}

impl World {
    fn energy(&self, seat: u8) -> u16 {
        self.g.seats[usize::from(seat)].energy
    }
}

/// Answers "yes" at the payment's question `q` and runs on until a priority
/// decision with an empty stack; returns it.
fn pay_through(w: &mut World, q: Decision) -> Decision {
    let yes = w.index(&q, code(class::CHOOSE, 1)).expect("yes");
    let mut d = decision(w.apply(&q, yes));
    for _ in 0..50 {
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return d;
        }
        d = decision(w.apply(&d, 0));
    }
    panic!("the payment never ended");
}

/// CR 107.14, 118.12: "you may pay two energy; if you do, draw two": yes
/// takes the two counters and the draw follows; with fewer the payment is
/// not offered and nothing is drawn.
#[test]
fn an_optional_energy_payment_takes_its_counters_and_is_not_asked_short() {
    let mut w = World::new(&[TOLL], 3);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    assert_eq!((q.kind, q.topic), (DecisionKind::Choose, Topic::YesNo));
    let end = pay_through(&mut w, q);
    assert_eq!(end.seat, seat);
    assert_eq!(w.energy(seat), 1, "two of three left");
    assert_eq!(w.hand(seat), hand + 2, "the draw followed");
    assert_eq!(armed.disarm(), 0);

    let mut w = World::new(&[TOLL], 1);
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let after = w.activate_and_pass(&d, 0);
    assert_eq!(after.kind, DecisionKind::Priority, "no question: one is short");
    assert_eq!((w.energy(seat), w.hand(seat)), (1, hand));
}

/// CR 107.14, 107.1b, 608.2c: "pay any amount of energy; draw that many": one
/// pick of a number from 0 up to the count held (never a row of yes or no),
/// the counters of that number leave, and the draw is that many.
#[test]
fn a_payment_of_any_amount_of_energy_is_one_bounded_pick() {
    let mut w = World::new(&[SCALE], 3);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    assert_eq!((q.kind, q.seat), (DecisionKind::Choose, seat));
    assert_eq!(q.count, 4, "0, 1, 2 or 3: no more than the three held");
    let mut d = decision(w.apply(&q, 2));
    for _ in 0..20 {
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            break;
        }
        d = decision(w.apply(&d, 0));
    }
    assert_eq!(w.energy(seat), 1, "two counters left, one remains");
    assert_eq!(w.hand(seat), hand + 2, "that many cards");
    assert_eq!(armed.disarm(), 0);
}

/// CR 107.14, 107.1c: each amount that is listed can be paid, also past 31, and one that is not is
/// refused. After an undo the same question stands, with the counters back.
#[test]
fn each_amount_listed_past_thirty_one_is_paid_again_after_an_undo() {
    use gx_core::control::{StepError, choose};
    let mut w = World::new(&[SCALE], 249);
    let d = w.priority();
    let seat = d.seat;
    let mut q = w.activate_and_pass(&d, 0);
    assert_eq!((q.kind, q.count), (DecisionKind::Choose, 250), "0 to 249");
    for paid in [31u16, 32, 33, 249] {
        let refused = w.with(|cx| {
            let f = cx.frame(q.frame).expect("its frame");
            choose::resume(cx, f, q, code(class::CHOOSE, 250))
        });
        assert_eq!(refused, Err(StepError::OutOfRange), "one more than is held");
        let i = w.index(&q, code(class::CHOOSE, paid.into())).expect("listed");
        let mark = open_mark::<J, (), St>(&mut w.g, &()).expect("a mark");
        let _ = w.apply(&q, i);
        assert_eq!(w.energy(seat), 249 - paid, "{paid} are paid");
        let mut keeps = [Event::ZERO; 16];
        rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), mark, &mut keeps, &[]).expect("undone");
        assert_eq!(w.energy(seat), 249);
        q = decision(w.step());
        assert_eq!((q.kind, q.count), (DecisionKind::Choose, 250));
    }
}

/// CR 107.14, 107.1b: a pick of 0 pays nothing and nothing follows; a payer
/// with no energy is not asked.
#[test]
fn paying_zero_or_holding_none_changes_nothing() {
    let mut w = World::new(&[SCALE], 3);
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    let mut d = decision(w.apply(&q, 0));
    for _ in 0..20 {
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            break;
        }
        d = decision(w.apply(&d, 0));
    }
    assert_eq!((w.energy(seat), w.hand(seat)), (3, hand));

    let mut w = World::new(&[SCALE], 0);
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let after = w.activate_and_pass(&d, 0);
    assert_eq!(after.kind, DecisionKind::Priority, "no question without energy");
    assert_eq!((w.energy(seat), w.hand(seat)), (0, hand));
}

/// CR 107.14, 118.3, 601.2h, D6 (undo): a payment of energy and mana whose
/// mana window ends without the mana is rolled back whole: the counters are
/// back and the seat's row is as it was before the payment began.
#[test]
fn an_energy_payment_whose_mana_cannot_be_made_is_undone() {
    let mut w = World::new(&[PAIR, FIELD, FIELD], 3);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    let before = w.g.seats[usize::from(seat)];
    let yes = w.index(&q, code(class::CHOOSE, 1)).expect("yes");
    let win = decision(w.apply(&q, yes));
    assert_eq!(win.topic, Topic::Mana);
    w.g.slots[at(seat, 2) as usize].status |= status::TAPPED;
    let first = w
        .index(&win, code(class::MANA, operand(at(seat, 1) as u16, 0)))
        .expect("the first source is listed");
    let end = decision(w.apply(&win, first));
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(w.energy(seat), 3, "the counters came back");
    assert_eq!(w.g.seats[usize::from(seat)], before, "the row is as it was");
    assert_eq!(w.hand(seat), hand, "nothing drawn");
    assert_eq!(armed.disarm(), 0);
}
